//! The VM sees a JSON snapshot and returns a bounded batch. No host objects
//! or live ECS handles cross the boundary. Commit happens in the tick barrier.
mod machines;
use super::{Game, GameEvent, Level, Progress, rules::Interaction};
use anyhow::{Context, Result, bail, ensure};
use ronin_core::{EntityId, InputFrame};
use ronin_project::{Program, Project};
use ronin_script::Vm;
use ronin_sim::TickContext;
use ronin_world::{Command, World};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::Arc};

pub(super) fn load(p: &Project) -> Result<Option<Vm>> {
    match p.language.as_str() {
        "rust" => Ok(None),
        "typescript" | "javascript" => {
            let code = p
                .program
                .as_ref()
                .context("E_SCRIPT_STALE: compile the current gameplay source")?;
            code.verify()?;
            Ok(Some(Vm::new(&code.js, &code.map)?))
        }
        _ => bail!("E_LANGUAGE: {}", p.language),
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Effect {
    Spawn {
        entity: String,
        position: [f32; 3],
        state: String,
        listen: Option<String>,
    },
    Remove {
        entity: String,
    },
    Transition {
        entity: String,
        from: String,
        to: String,
        guard: bool,
    },
    Flag {
        key: String,
        value: bool,
    },
    Item {
        entity: String,
        item: String,
        delta: i32,
    },
    Emit {
        name: String,
        data: Value,
    },
    EmitFrom {
        name: String,
        source: String,
        target: Option<String>,
        data: Value,
    },
    Play {
        entity: String,
        clip: String,
    },
    Hide {
        entity: String,
    },
    Set {
        key: String,
        value: Value,
    },
    Objective {
        text: String,
    },
    Sound {
        name: String,
        entity: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    #[serde(default)]
    sdk_major: Option<u32>,
    commands: Vec<Effect>,
}

// The v1 protocol predates a version field. Check the envelope before applying
// any effects, including effects from a hot-reload migration.
fn call(vm: &mut Vm, mut request: Value, project: &Project) -> Result<Response> {
    if project.sdk_major == 2 {
        ensure!(project.manifest.len() <= 1024, "E_SDK_LIMIT: resources");
        request["sdk_major"] = json!(project.sdk_major);
        request["resources"] = Value::Array(
            project
                .manifest
                .iter()
                .map(|(id, spec)| {
                    let asset = project
                        .assets
                        .get(id)
                        .context("E_RESOURCE_MISSING: manifest entry")?;
                    Ok(json!({"id":id,"profile":spec.profile,"revision":asset.revision}))
                })
                .collect::<Result<_>>()?,
        );
    }
    let raw = vm.call(&request)?;
    let expected = (project.sdk_major == 2).then_some(project.sdk_major);
    let response: Response =
        serde_json::from_value(raw).context("E_SCRIPT_RESPONSE: invalid command")?;
    ensure!(
        response.sdk_major == expected,
        "E_SDK_VERSION: expected SDK {} response",
        project.sdk_major
    );
    Ok(response)
}

fn identifier(id: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'-' | b'_'))
            && !matches!(id, "__proto__" | "constructor" | "prototype"),
        "E_SCRIPT_ID: {id:?}"
    );
    Ok(())
}

fn snapshot(world: &World, p: &Progress, seed: u64, machines: &machines::Batch) -> Result<Value> {
    let entities = world
        .query("Transform")?
        .into_iter()
        .map(|id| -> Result<Value> {
            let entity = world.entity(&id)?;
            let tag = entity
                .components
                .get("Tag")
                .and_then(|v| v["value"].as_str());
            let position = if id.0 == "player" {
                p.position
            } else {
                world.global(&id)?.w_axis.truncate().to_array()
            };
            let mut row = json!({"id":id,"position":position,"tag":tag});
            if let Some(machine) = machines.view(&id) {
                row["machine"] = machine;
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"phase":"tick","tick":0,"actor":"player","seed":(seed^(seed>>32)) as u32,
        "actions":{"movement":[0,0],"look":[0,0],"pressed":[],"held":[]},
        "entities":entities,"flags":p.custom_flags,"inventory":p.items,"state":p.script_state,
        "events":[],"event_records":[],"interactions":[]}),
    )
}

pub(super) fn valid_state(p: &Progress) -> Result<()> {
    for key in p
        .items
        .keys()
        .chain(p.custom_flags.keys())
        .chain(p.script_state.keys())
    {
        identifier(key)?;
    }
    ensure!(
        p.items.values().all(|count| *count <= 1_000_000),
        "E_SCRIPT_INVENTORY"
    );
    ensure!(
        p.objective
            .as_ref()
            .is_none_or(|s| s.chars().count() <= 120 && !s.chars().any(char::is_control)),
        "E_SCRIPT_TEXT"
    );
    ensure!(
        serde_json::to_vec(&(&p.items, &p.custom_flags, &p.script_state, &p.clips))?.len() <= 32768,
        "E_SCRIPT_LIMIT: persisted values"
    );
    Ok(())
}
fn store(p: &mut Progress, key: String, value: Value) -> Result<()> {
    identifier(&key)?;
    p.script_state.insert(key, value);
    Ok(())
}

fn emit(
    p: &mut Progress,
    c: &mut TickContext<'_>,
    name: String,
    source: String,
    target: Option<String>,
    data: Value,
) -> Result<()> {
    identifier(&name)?;
    let origin = EntityId(source.clone());
    // The virtual actor also exists for games with no controller.
    ensure!(
        source == "player" || c.world.contains(&origin),
        "E_SCRIPT_SOURCE: {source}"
    );
    if let Some(id) = &target {
        ensure!(
            c.world.contains(&id.as_str().into()),
            "E_SCRIPT_TARGET: {id}"
        );
    }
    let at = target.as_ref().unwrap_or(&source);
    let position = if at == "player" {
        p.position
    } else {
        c.world
            .global(&at.as_str().into())?
            .w_axis
            .truncate()
            .to_array()
    };
    let event = GameEvent {
        name,
        source,
        target,
        data,
        direction: None,
    };
    c.emit(0, origin.clone(), &event.name, json!(event))?;
    c.present(
        0,
        origin,
        &event.name,
        json!({"source":event.source,"target":event.target,"position":position,"data":event.data}),
    )?;
    // Legacy last-payload lookup is never used to route a later occurrence.
    p.event_data.insert(event.name.clone(), event.data.clone());
    p.events.push(event.name.clone());
    p.event_records.push(event);
    Ok(())
}

pub(super) fn run(
    vm: &mut Vm,
    p: &mut Progress,
    c: &mut TickContext<'_>,
    seed: u64,
    project: &Project,
    interaction: Option<&Interaction>,
) -> Result<()> {
    let mut machines = machines::Batch::begin(project.sdk_major, p, c)?;
    let mut req = snapshot(c.world, p, seed, &machines)?;
    req["tick"] = json!(c.tick);
    req["actions"] = json!({"movement":c.input.movement,"look":c.input.look,"pressed":c.edges.pressed,"held":c.edges.held});
    req["events"] = json!(p.event_records.iter().map(|e| &e.name).collect::<Vec<_>>());
    req["event_records"] = json!(p.event_records);
    if let Some(hit) = interaction {
        req["interactions"] = json!([hit]);
    }
    let reply = call(vm, req, project)?;
    let mut hidden = BTreeSet::new();
    for effect in reply.commands {
        match effect {
            Effect::Spawn {
                entity,
                position,
                state,
                listen,
            } => machines.spawn(c, entity, position, state, listen)?,
            Effect::Remove { entity } => machines.remove(c, entity)?,
            Effect::Transition {
                entity,
                from,
                to,
                guard,
            } => machines.request(entity, from, to, guard)?,
            Effect::Flag { key, value } => {
                identifier(&key)?;
                p.custom_flags.insert(key, value);
            }
            Effect::Item {
                entity,
                item,
                delta,
            } => {
                identifier(&item)?;
                ensure!(entity == "player", "E_SCRIPT_ACTOR: {entity}");
                let slot = p.items.entry(item).or_default();
                *slot = slot
                    .checked_add_signed(delta)
                    .filter(|v| *v <= 1_000_000)
                    .context("E_SCRIPT_INVENTORY: invalid count")?;
            }
            Effect::Emit { name, data } => {
                emit(
                    p,
                    c,
                    name,
                    "player".into(),
                    interaction.and_then(|hit| hit.target.clone()),
                    data,
                )?;
            }
            Effect::EmitFrom {
                name,
                source,
                target,
                data,
            } => {
                emit(p, c, name, source, target, data)?;
            }
            Effect::Play { entity, clip } => {
                identifier(&clip)?;
                let id = EntityId(entity.clone());
                ensure!(!hidden.contains(&id), "E_SCRIPT_ANIMATION: hidden entity");
                let render = c.world.component(&id, "Renderable")?;
                let name = render["asset"]
                    .as_str()
                    .context("E_SCRIPT_ANIMATION: missing asset")?;
                let asset = project
                    .assets
                    .get(name)
                    .context("E_SCRIPT_ANIMATION: missing asset")?;
                ensure!(
                    asset.bundle.clips.iter().any(|v| v.id == clip),
                    "E_SCRIPT_ANIMATION: {entity}/{clip}"
                );
                p.clips.insert(entity, (clip, c.tick));
            }
            Effect::Hide { entity } => {
                let id = EntityId(entity);
                let components = &c.world.entity(&id)?.components;
                ensure!(
                    !components.contains_key("Collider") && hidden.insert(id.clone()),
                    "E_SCRIPT_HIDE: {id}"
                );
                p.clips.remove(&id.0);
                for name in ["Renderable", "Animator", "Interaction", "InteractionPolicy"] {
                    if components.contains_key(name) {
                        c.queue(Command::RemoveComponent(id.clone(), name.into()))?;
                    }
                }
            }
            Effect::Set { key, value } => store(p, key, value)?,
            Effect::Objective { text } => {
                ensure!(
                    text.chars().count() <= 120 && !text.chars().any(char::is_control),
                    "E_SCRIPT_TEXT"
                );
                p.objective = Some(text);
            }
            Effect::Sound { name, entity } => {
                identifier(&name)?;
                let id = EntityId(entity);
                let pos = c.world.global(&id)?.w_axis.truncate().to_array();
                c.present(2, id, &name, json!({"position":pos}))?;
            }
        }
    }
    machines.commit(c)?;
    valid_state(p)
}

impl Game {
    pub fn script_metrics(&self) -> Value {
        self.vm
            .as_ref()
            .map_or_else(|| json!({"language":"rust"}), Vm::metrics)
    }

    /// Smoke test a revision, migrate only declared data and advance exactly
    /// one private tick. Never publish commands from an unsuccessful VM.
    pub fn reload_script(&mut self, program: Program, input: &InputFrame) -> Result<Value> {
        ensure!(self.vm.is_some(), "E_LANGUAGE: no active VM");
        program.verify()?;
        let mut project = self.project.clone();
        let from = project
            .program
            .as_ref()
            .context("E_SCRIPT_STALE")?
            .hash
            .clone();
        let to = program.hash.clone();
        project.revision = ronin_core::digest(&(&project.revision, &to))?;
        project.program = Some(Arc::new(program));
        let mut state = self.state.clone();
        let mut vm = load(&project)?.context("E_SCRIPT_STALE")?;
        let machines = machines::Batch::read(project.sdk_major, self.world())?;
        let mut request = snapshot(self.world(), &state, self.seed, &machines)?;
        request["phase"] = json!("migrate");
        request["tick"] = json!(self.tick());
        let response = call(&mut vm, request, &project).context("E_MIGRATION")?;
        for op in response.commands {
            let Effect::Set { key, value } = op else {
                bail!("E_MIGRATION: only declared state may change")
            };
            store(&mut state, key, value)?;
        }
        valid_state(&state)?;
        let mut level = Level::new(self.world(), &project.assets)?;
        level.anchors.clone_from(&self.level.anchors);
        level.restore_pose(&state, self.tick())?;
        let mut candidate = Game {
            timings: Default::default(),
            vm: Some(vm),
            scene_revision: ronin_core::digest(&(&self.scene_revision, &to))?,
            project,
            level,
            scene: self.scene.clone(),
            seed: self.seed,
            sim: self.sim.fork()?,
            state,
        };
        candidate.step(input)?;
        *self = candidate;
        Ok(json!({"ok":true,"previous":from,"revision":to,"tick":self.tick()}))
    }
}
