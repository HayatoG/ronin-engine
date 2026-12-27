//! The VM sees a JSON snapshot and returns a bounded batch. No host objects
//! or live ECS handles cross the boundary. Commit happens in the tick barrier.
use super::{Game, Level, Progress};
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
    commands: Vec<Effect>,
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

fn snapshot(world: &World, p: &Progress, seed: u64) -> Result<Value> {
    let mut flags = json!(p.flags);
    let mut inventory = json!(p.inventory);
    for (key, &value) in &p.custom_flags {
        flags[key] = json!(value);
    }
    for (key, &value) in &p.items {
        inventory[key] = json!(value);
    }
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
            Ok(json!({"id":id,"position":position,"tag":tag}))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"phase":"tick","tick":0,"actor":"player","seed":(seed^(seed>>32)) as u32,
        "actions":{"movement":[0,0],"look":[0,0],"pressed":[],"held":[]},
        "entities":entities,"flags":flags,"inventory":inventory,"state":p.script_state,
        "events":[],"interactions":[]}),
    )
}

fn valid_state(p: &Progress) -> Result<()> {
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

pub(super) fn run(
    vm: &mut Vm,
    p: &mut Progress,
    c: &mut TickContext<'_>,
    seed: u64,
    project: &Project,
) -> Result<()> {
    let mut req = snapshot(c.world, p, seed)?;
    req["tick"] = json!(c.tick);
    req["actions"] = json!({"movement":c.input.movement,"look":c.input.look,"pressed":c.edges.pressed,"held":c.edges.held});
    let mut events = p.events.clone();
    events.extend(c.events().iter().map(|e| e.name.clone()));
    req["events"] = json!(events);
    if c.edges.pressed.contains("interact") {
        req["interactions"] = json!([{"actor":"player","target":p.target}]);
    }
    let reply: Response =
        serde_json::from_value(vm.call(&req)?).context("E_SCRIPT_RESPONSE: invalid command")?;
    let mut hidden = BTreeSet::new();
    for effect in reply.commands {
        match effect {
            Effect::Flag { key, value } => {
                identifier(&key)?;
                match key.as_str() {
                    "key_taken" => p.flags.key_taken = value,
                    "gate_open" => p.flags.gate_open = value,
                    "crossed" => bail!("E_SCRIPT_READONLY: physical crossing"),
                    "chest_open" => p.flags.chest_open = value,
                    "victory" => p.flags.victory = value,
                    _ => {
                        p.custom_flags.insert(key, value);
                    }
                }
            }
            Effect::Item {
                entity,
                item,
                delta,
            } => {
                identifier(&item)?;
                ensure!(entity == "player", "E_SCRIPT_ACTOR: {entity}");
                let slot = match item.as_str() {
                    "key" => &mut p.inventory.key,
                    "seal" => &mut p.inventory.seal,
                    _ => p.items.entry(item).or_default(),
                };
                *slot = slot
                    .checked_add_signed(delta)
                    .filter(|v| *v <= 1_000_000)
                    .context("E_SCRIPT_INVENTORY: invalid count")?;
            }
            Effect::Emit { name, data } => {
                identifier(&name)?;
                p.event_data.insert(name.clone(), data);
                p.event(&name);
            }
            Effect::Play { entity, clip } => {
                identifier(&clip)?;
                let id = EntityId(entity.clone());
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
                for name in ["Renderable", "Interaction"] {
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
        let mut request = snapshot(self.world(), &state, self.seed)?;
        request["phase"] = json!("migrate");
        request["tick"] = json!(self.tick());
        let response: Response =
            serde_json::from_value(vm.call(&request)?).context("E_MIGRATION")?;
        for op in response.commands {
            let Effect::Set { key, value } = op else {
                bail!("E_MIGRATION: only declared state may change")
            };
            store(&mut state, key, value)?;
        }
        valid_state(&state)?;
        let mut level = Level::new(self.world(), &project.assets)?;
        level.anchors.clone_from(&self.level.anchors);
        level.restore_pose(&state)?;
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
