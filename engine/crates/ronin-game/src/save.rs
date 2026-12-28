//! Portable single-player saves. A slot consists of the current file and its
//! last verified revision (.bak). BLAKE3 detects incomplete writes and damage.
//! Only load games from trusted sources. A checksum is not a signature.
use super::{Game, Progress, level::Level, live::Anchors};
use anyhow::{Context, Result, bail, ensure};
use ronin_core::{RevisionId, digest};
use ronin_project::Project;
use ronin_sim::{LogicalState, Simulation};
use ronin_world::{Command, Spawn, World};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const VERSION: u32 = 2;
const MAX_BYTES: u64 = 16 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema_version: u32,
    blake3: String,
    data: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    project: String,
    project_revision: String,
    sdk_major: u32,
    scene: String,
    scene_revision: String,
    assets: BTreeMap<String, RevisionId>,
    seed: u64,
    progress: Value,
    entities: Vec<Spawn>,
    anchors: Anchors,
    simulation: LogicalState,
}

fn versions(project: &Project) -> BTreeMap<String, RevisionId> {
    project
        .assets
        .iter()
        .map(|(id, asset)| (id.clone(), asset.revision.clone()))
        .collect()
}

fn validate(world: &World, p: &Progress, project: &Project, tick: u64) -> Result<()> {
    super::script::valid_state(p)?;
    for entity in p.clips.keys() {
        let render = world.component(&entity.as_str().into(), "Renderable")?;
        let asset = render["asset"]
            .as_str()
            .and_then(|k| project.assets.get(k))
            .context("E_SAVE: clip asset")?;
        p.clip_sample(entity, None, &asset.bundle, tick)?;
    }
    for entity in p.traversing.keys() {
        world.component(&entity.as_str().into(), "Passage")?;
    }
    ensure!(
        p.position.iter().all(|x| x.abs() <= 1e6)
            && (-50.0..=0.0).contains(&p.vertical_velocity)
            && p.yaw.is_finite()
            && (-0.95..=0.95).contains(&p.pitch),
        "E_SAVE: invalid movement"
    );
    let locomotion = json!(&p.locomotion);
    ensure!(
        locomotion["fade"].as_u64().is_some_and(|x| x <= 10)
            && locomotion["cursor"].as_u64().is_some_and(|x| x < 40),
        "E_SAVE: invalid locomotion cursor"
    );
    if world.contains(&"player".into()) {
        ensure!(
            world.transform(&"player".into())?.translation == p.position,
            "E_SAVE: player transform"
        );
    }
    if let Some(target) = &p.target {
        ensure!(
            world.contains(&target.as_str().into()),
            "E_SAVE: invalid interaction target"
        );
    }
    Ok(())
}

impl Save {
    fn encode(game: &Game) -> Result<Envelope> {
        validate(game.world(), &game.state, &game.project, game.tick())?;
        let entities = game
            .world()
            .query("Transform")?
            .iter()
            .map(|id| game.world().entity(id).cloned())
            .collect::<Result<Vec<_>>>()?;
        let data = serde_json::to_value(Self {
            project: game.project.id.clone(),
            project_revision: game.project.revision.clone(),
            sdk_major: game.project.sdk_major,
            scene: game.scene.clone(),
            scene_revision: game.scene_revision.clone(),
            assets: versions(&game.project),
            seed: game.seed,
            progress: json!(game.state),
            entities,
            anchors: game.level.anchors.clone(),
            simulation: game.sim.logical_state(),
        })?;
        Ok(Envelope {
            schema_version: VERSION,
            blake3: digest(&(VERSION, &data))?,
            data,
        })
    }

    fn decode(mut envelope: Envelope) -> Result<Self> {
        if envelope.schema_version == 0 {
            // The v0 fixture used player_position and predated part bindings.
            // Migrate only this private copy after checking the original seal.
            let root = envelope
                .data
                .as_object_mut()
                .context("E_MIGRATION: expected object")?;
            let progress = root
                .get_mut("progress")
                .and_then(Value::as_object_mut)
                .context("E_MIGRATION: missing progress")?;
            let position = progress
                .remove("player_position")
                .context("E_MIGRATION: missing player_position")?;
            ensure!(
                progress.insert("position".into(), position).is_none()
                    && root.insert("anchors".into(), json!({})).is_none(),
                "E_MIGRATION: ambiguous fields"
            );
        }
        serde_json::from_value(envelope.data).context("E_SAVE: invalid document")
    }

    fn restore(mut self, root: &Path, version: u32) -> Result<Game> {
        // Content changes require an exact, game-owned opt-in. A schema upgrade
        // alone never permits another project, arbitrary edits or asset drift.
        let migration = if version < 2 && root.join("migrations/save-v1.json").try_exists()? {
            let data: Value = serde_json::from_slice(&ronin_project::read_local(
                root,
                "migrations/save-v1.json",
                65536,
            )?)?;
            (data["schema_version"] == 1
                && data["from_project"] == self.project_revision
                && data["scenes"][&self.scene] == self.scene_revision)
                .then_some(data)
        } else {
            None
        };
        let project = if let Some(data) = &migration {
            let current = ronin_project::load_runtime(root)?;
            ensure!(
                data["to_project"] == current.revision,
                "E_SAVE_CONTENT: changed migration destination"
            );
            current
        } else {
            ronin_project::load_for_save(root, &self.project_revision)?
        };
        ensure!(
            self.project == project.id
                && (self.sdk_major == project.sdk_major
                    || migration
                        .as_ref()
                        .is_some_and(|data| data["from_sdk_major"] == self.sdk_major
                            && data["to_sdk_major"] == project.sdk_major))
                && self.assets == versions(&project),
            "E_SAVE_CONTENT: incompatible project, SDK or asset revisions"
        );
        let mut scene = ronin_scene::load(root, &self.scene)?;
        let original = ronin_scene::bindings::map(&scene, &project.assets)?;
        ensure!(
            migration.is_some()
                || self.scene_revision
                    == digest(&(&self.project_revision, &self.scene, &original))?,
            "E_SAVE_CONTENT: incompatible scene"
        );
        let mut world = World::default();
        ensure!(self.entities.len() <= 65_536, "E_LIMIT: saved entities");
        for row in self.entities {
            world.queue(Command::Spawn(row));
        }
        world.flush()?;
        // Check the original digest before changing any component or payload.
        let mut sim = Simulation::from_logical(self.seed, world, self.simulation)?;
        let mut scripts = sim.logical_state().scripts().clone();
        let active = sim.tick() != 0 || scripts != json!({});
        if active {
            ensure!(
                scripts["revision"] == self.scene_revision,
                "E_SAVE_CONTENT: incompatible simulation scene"
            );
            let mut committed = scripts["game"].clone();
            let mut saved = self.progress.clone();
            for data in [&mut committed, &mut saved] {
                let fields = data.as_object_mut().context("E_SAVE: invalid game state")?;
                for name in ["events", "event_data", "event_records"] {
                    fields.remove(name);
                }
            }
            ensure!(saved == committed, "E_SAVE: inconsistent gameplay state");
        }
        let mut world = sim.world().fork()?;
        if migration.is_some() {
            // v1 did not have these components. Keep transforms and removals
            // from the save, including objects already hidden by the game.
            for kind in ["Passage", "InteractionPolicy", "Surface"] {
                for id in scene.world.query(kind)? {
                    world.queue(Command::SetComponent(
                        id.clone(),
                        kind.into(),
                        scene.world.component(&id, kind)?.clone(),
                    ));
                }
            }
            world.flush()?;
        }
        if version < 2 {
            super::compat::upgrade(&mut self.progress, active && migration.is_some())?;
        }
        let mut progress: Progress =
            serde_json::from_value(self.progress).context("E_SAVE: invalid progress")?;
        progress.clear_events();
        if !active {
            let mut initial = Progress::default();
            if world.contains(&"player".into()) {
                initial.position = world.transform(&"player".into())?.translation;
            }
            ensure!(initial == progress, "E_SAVE: inconsistent initial state");
        }
        scene.world = world;
        ronin_scene::bindings::map(&scene, &project.assets)?;
        let mut level = Level::new(&scene.world, &project.assets)?;
        if migration.is_some() {
            level.resume_traversal(&mut progress);
        }
        validate(&scene.world, &progress, &project, sim.tick())?;
        progress.project(&scene.world, sim.tick())?;
        level.restore_pose(&progress, sim.tick())?;
        let scene_revision = digest(&(&project.revision, &self.scene, &original))?;
        if version < 2 || self.project_revision != project.revision {
            if active {
                scripts["revision"] = json!(scene_revision);
                if version < 2 {
                    scripts["game"] = json!(progress);
                }
            }
            sim = sim.reconcile(scene.world, scripts)?;
        }
        let mut game = Game {
            timings: Default::default(),
            vm: super::script::load(&project)?,
            project,
            scene: self.scene,
            scene_revision,
            level,
            state: progress,
            sim,
            seed: self.seed,
        };
        for (entity, parts) in self.anchors {
            for part in parts {
                game.bind_part(entity.clone(), part)?;
            }
        }
        Ok(game)
    }
}

fn sibling(path: &Path, suffix: &str) -> Result<PathBuf> {
    let mut name = path
        .file_name()
        .context("E_PATH: expected save file")?
        .to_owned();
    name.push(suffix);
    Ok(path.with_file_name(name))
}

fn directory(path: &Path) -> &Path {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.is_file(),
                "E_PATH: expected regular file {}",
                path.display()
            );
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

enum Slot {
    Absent,
    Damaged,
    Valid(Envelope, Vec<u8>),
}

fn slot(path: &Path) -> Result<Slot> {
    if !exists(path)? {
        return Ok(Slot::Absent);
    }
    let mut bytes = vec![];
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "E_LIMIT: save size");
    let Ok(envelope) = serde_json::from_slice::<Envelope>(&bytes) else {
        // A newer version may have changed the envelope itself. Keep it
        // intact even when a compatible backup exists.
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes)
            && value["schema_version"]
                .as_u64()
                .is_some_and(|v| v > u64::from(VERSION))
        {
            bail!("E_VERSION: unsupported save format");
        }
        return Ok(Slot::Damaged);
    };
    ensure!(
        envelope.schema_version <= VERSION,
        "E_VERSION: unsupported save {}",
        envelope.schema_version
    );
    if envelope.blake3 != digest(&(envelope.schema_version, &envelope.data))? {
        return Ok(Slot::Damaged);
    }
    Ok(Slot::Valid(envelope, bytes))
}

fn install(path: &Path, bytes: &[u8]) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let (mut file, temp) = loop {
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = sibling(path, &format!(".tmp.{}.{unique}", std::process::id()))?;
        match File::create_new(&name) {
            Ok(file) => break (file, name),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let result = (|| -> Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        #[cfg(unix)]
        File::open(directory(path))?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Publish via a sibling temporary file. The previous verified primary is
/// durably installed as backup before replacing the current slot.
pub fn write(game: &Game, path: &Path) -> Result<Value> {
    let envelope = Save::encode(game)?;
    let bytes = serde_json::to_vec(&envelope)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "E_LIMIT: save size");
    let backup = sibling(path, ".bak")?;
    let lock = sibling(path, ".lock")?;
    fs::create_dir_all(directory(path))?;
    exists(&lock)?;
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock)?;
    guard
        .try_lock()
        .context("E_SAVE_BUSY: another writer owns this slot")?;
    let old = slot(path)?;
    let prior = slot(&backup)?;
    let has_backup = match old {
        Slot::Valid(_, old_bytes) => {
            install(&backup, &old_bytes)?;
            true
        }
        Slot::Damaged if !matches!(prior, Slot::Valid(..)) => {
            bail!("E_SAVE_INTEGRITY: no verified prior revision")
        }
        _ => matches!(prior, Slot::Valid(..)),
    };
    install(path, &bytes)?;
    Ok(
        json!({"ok":true,"schema_version":VERSION,"tick":game.tick(),"scene":game.scene,
        "blake3":envelope.blake3,"backup":has_backup,"bytes":bytes.len()}),
    )
}

/// Load a portable save without depending on editable asset sources.
pub fn read(root: &Path, path: &Path) -> Result<Game> {
    Ok(read_with_report(root, path)?.0)
}

/// A missing, torn or checksum-invalid primary can use the last valid revision.
/// Never silently downgrade an unsupported version or incompatible project.
pub fn read_with_report(root: &Path, path: &Path) -> Result<(Game, Value)> {
    let (envelope, recovered) = match slot(path)? {
        Slot::Valid(data, _) => (data, false),
        Slot::Absent | Slot::Damaged => match slot(&sibling(path, ".bak")?)? {
            Slot::Valid(data, _) => (data, true),
            _ => bail!("E_SAVE_INTEGRITY: no valid primary or backup"),
        },
    };
    let from = envelope.schema_version;
    let game = Save::decode(envelope)?.restore(root, from)?;
    let tick = game.tick();
    Ok((
        game,
        json!({"ok":true,"schema_version":VERSION,"recovered":recovered,"tick":tick,
        "migrated_from":(from!=VERSION).then_some(from)}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ronin_core::InputFrame;
    use ronin_sim::Work;
    use tempfile::tempdir;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard")
    }

    fn game() -> Result<Game> {
        Game::open(&root(), "courtyard", 48291)
    }

    // Use the shipped, frozen action sequence. Keep this crate independent of
    // the scenario runner, which itself depends on the game.
    fn inputs() -> Result<Vec<InputFrame>> {
        let run: Value =
            serde_json::from_slice(&fs::read(root().join("tests/complete_run.json"))?)?;
        let mut input = InputFrame::default();
        let mut result = vec![];
        for tick in 1..=run["max_ticks"].as_u64().unwrap() {
            for event in run["inputs"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["tick"] == tick)
            {
                let v = event["value"].as_f64().unwrap() as f32;
                match event["action"].as_str().unwrap() {
                    "move_x" => input.movement[0] = v,
                    "move_y" => input.movement[1] = v,
                    "interact" if v == 1. => {
                        input.held.insert("interact".into());
                    }
                    "interact" => {
                        input.held.remove("interact");
                    }
                    _ => bail!("unexpected action"),
                }
            }
            result.push(input.clone());
        }
        Ok(result)
    }

    #[test]
    fn r10_open_gate_reload_finish_and_revisit_looted_chest() -> Result<()> {
        let dir = tempdir()?;
        let slot = dir.path().join("slots/partida-壱.json");
        let mut game = game()?;
        game.bind_part("reward_chest".into(), "hinge_left".into())?;
        let mut seals = 0;
        let mut victories = 0;
        for input in inputs()? {
            game.step(&input)?;
            seals += game
                .state
                .events
                .iter()
                .filter(|e| e.as_str() == "seal_collected")
                .count();
            victories += game
                .state
                .events
                .iter()
                .filter(|e| e.as_str() == "victory")
                .count();
            if [62, 91, 248, 272, 322, 360].contains(&game.tick()) {
                assert!(game.state.flags.gate_open);
                if game.tick() == 91 {
                    assert!((0.0..1.0).contains(&game.state.gate_phase()));
                }
                if game.tick() == 272 {
                    assert!((0.0..1.0).contains(&game.state.lid_phase()));
                }
                write(&game, &slot)?;
                let restored = read(&root(), &slot)?;
                let mut expected = game.state.clone();
                expected.clear_events();
                assert_eq!(restored.state, expected);
                assert_eq!(restored.world().snapshot(), game.world().snapshot());
                assert_eq!(restored.level.anchors, game.level.anchors);
                assert_eq!(restored.sim.digest(), game.sim.digest());
                assert!(restored.sim.presentation().is_empty());
                assert!(
                    restored
                        .world()
                        .component(&"key".into(), "Renderable")
                        .is_err()
                );
                assert!(
                    restored
                        .world()
                        .component(&"key".into(), "Interaction")
                        .is_err()
                );
                for id in ["gate_frame/gate", "reward_chest/lid"] {
                    let a = restored.level.collider_pose(id)?;
                    let b = game.level.collider_pose(id)?;
                    assert_eq!(a.center, b.center);
                    assert_eq!(a.rotation, b.rotation);
                }
                game = restored;
            }
        }
        assert_eq!((seals, victories), (1, 1));
        assert!(game.state.flags.victory);
        // Walk back from the altar to the chest and press interact again.
        for _ in 0..60 {
            game.step(&InputFrame {
                movement: [-1., 0.],
                ..Default::default()
            })?;
        }
        let p = glam::Vec3::from_array(game.state.position);
        assert!(p.distance(game.position("reward_chest")?.into()) < 1.5);
        game.step(&InputFrame {
            held: ["interact".into()].into(),
            ..Default::default()
        })?;
        assert_eq!(game.state.events, ["interaction_denied"]);
        assert_eq!(game.state.inventory.seal, 0);
        assert!(game.state.flags.victory);
        Ok(())
    }

    #[test]
    fn parent_relationship_pending_timer_and_held_input_survive_load() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("save");
        let mut game = game()?;
        game.sim.schedule(
            1,
            0,
            "sun".into(),
            Work::Transaction {
                commands: vec![Command::Reparent("sun".into(), Some("player".into()))],
            },
        )?;
        game.sim.schedule(
            3,
            0,
            "player".into(),
            Work::Timer {
                name: "later".into(),
                data: json!({}),
            },
        )?;
        let held = InputFrame {
            held: ["interact".into()].into(),
            ..Default::default()
        };
        game.step(&held)?;
        assert_eq!(game.state.events, ["interaction_denied"]);
        write(&game, &path)?;
        let mut restored = read(&root(), &path)?;
        assert_eq!(
            restored.world().entity(&"sun".into())?.parent,
            Some("player".into())
        );
        restored.step(&held)?;
        assert!(restored.state.events.is_empty());
        restored.step(&held)?;
        assert_eq!(restored.sim.counters().timers, 1);
        Ok(())
    }

    #[test]
    fn interruption_and_corrupt_primary_keep_verified_backup() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("save");
        let mut game = game()?;
        write(&game, &path)?;
        let initial = fs::read(&path)?;
        let stale = sibling(&path, ".tmp.123.2")?;
        fs::write(&stale, b"unfinished")?;
        assert_eq!(read(&root(), &path)?.tick(), 0);
        game.step(&InputFrame::default())?;
        let report = write(&game, &path)?;
        assert_eq!(report["backup"], true);
        let backup = sibling(&path, ".bak")?;
        assert_eq!(fs::read(&backup)?, initial);
        let mut corrupt: Value = serde_json::from_slice(&fs::read(&path)?)?;
        corrupt["data"]["seed"] = json!(12345);
        for bytes in [b"{".to_vec(), serde_json::to_vec(&corrupt)?] {
            fs::write(&path, bytes)?;
            let (recovered, status) = read_with_report(&root(), &path)?;
            assert_eq!(status["recovered"], true);
            assert_eq!(recovered.tick(), 0);
        }
        write(&game, &path)?;
        assert_eq!(fs::read(&backup)?, initial);
        assert_eq!(read(&root(), &path)?.tick(), 1);
        fs::remove_file(&path)?;
        assert_eq!(read(&root(), &path)?.tick(), 0);
        fs::write(&backup, b"broken")?;
        assert!(read(&root(), &path).is_err());
        assert_eq!(fs::read(stale)?, b"unfinished");
        Ok(())
    }

    #[test]
    fn concurrent_writer_cannot_displace_the_current_revision() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("save");
        let mut game = game()?;
        write(&game, &path)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .open(sibling(&path, ".lock")?)?;
        lock.try_lock()?;
        game.step(&InputFrame::default())?;
        let error = write(&game, &path).unwrap_err();
        assert!(error.to_string().contains("E_SAVE_BUSY"));
        assert_eq!(read(&root(), &path)?.tick(), 0);
        drop(lock);
        write(&game, &path)?;
        assert_eq!(read(&root(), &path)?.tick(), 1);
        Ok(())
    }

    fn reseal(envelope: &mut Envelope) -> Result<Vec<u8>> {
        envelope.blake3 = digest(&(envelope.schema_version, &envelope.data))?;
        Ok(serde_json::to_vec(envelope)?)
    }

    #[test]
    fn only_the_complete_ronin_license_transition_can_migrate_a_save() -> Result<()> {
        let work = tempdir()?;
        let dir = work.path();
        let copy = |name: &Path| -> Result<()> {
            let dest = dir.join(name);
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::copy(root().join(name), dest)?;
            Ok(())
        };
        copy(Path::new("ronin.toml"))?;
        for folder in ["scenes", "prefabs", "input", "scripts", "src"] {
            for file in fs::read_dir(root().join(folder))? {
                copy(&Path::new(folder).join(file?.file_name()))?;
            }
        }
        let index = "assets/manifest.json";
        let current: Value = serde_json::from_slice(&fs::read(root().join(index))?)?;
        let mut old = current.clone();
        for asset in old["assets"].as_array_mut().unwrap() {
            assert_eq!(asset["license"], "MIT OR Apache-2.0");
            asset["license"] = json!("LicenseRef-Ronin-Local");
            for file in ["glb", "manifest"] {
                copy(Path::new(asset[file].as_str().unwrap()))?;
            }
        }
        let path = dir.join("old.json");
        fs::write(dir.join(index), serde_json::to_vec(&old)?)?;
        let mut legacy = Game::open(dir, "courtyard", 48291)?;
        let mut active = game()?;
        assert_ne!(legacy.project.revision, active.project.revision);
        for tick in [0, 91] {
            for input in inputs()?.iter().take(tick) {
                legacy.step(input)?;
                active.step(input)?;
            }
            write(&legacy, &path)?;
            let bytes = fs::read(&path)?;
            let restored = read(&root(), &path)?;
            assert_eq!(restored.project.revision, active.project.revision);
            assert_eq!(restored.scene_revision, active.scene_revision);
            assert_eq!(restored.sim.digest(), active.sim.digest());
            assert_eq!(fs::read(&path)?, bytes);
            let new = dir.join("new.json");
            write(&restored, &new)?;
            assert_eq!(read(&root(), &new)?.sim.digest(), active.sim.digest());
            assert!(read(dir, &new).is_err(), "reverse migration");
        }

        // Even a correctly sealed envelope must carry the old scene digest
        // and the original logical state until both have been checked.
        for ptr in ["/scene_revision", "/simulation/digest"] {
            let mut tampered = Save::encode(&legacy)?;
            *tampered.data.pointer_mut(ptr).unwrap() = json!(active.scene_revision);
            let bad = dir.join("bad.json");
            fs::write(&bad, reseal(&mut tampered)?)?;
            assert!(read(&root(), &bad).is_err(), "{ptr}");
        }
        let mut mixed = current.clone();
        mixed["assets"][0]["license"] = json!("LicenseRef-User");
        fs::write(dir.join(index), serde_json::to_vec(&mixed)?)?;
        assert!(read(dir, &path).is_err(), "mixed licenses");
        fs::write(dir.join(index), serde_json::to_vec(&current)?)?;
        assert_eq!(read(dir, &path)?.sim.digest(), active.sim.digest());
        fs::write(dir.join("input/actions.json"), b"{}")?;
        let error = read(dir, &path).err().unwrap();
        assert!(error.to_string().contains("E_SAVE_CONTENT"));
        Ok(())
    }

    #[test]
    fn legacy_migrates_in_memory_and_future_slot_is_never_overwritten() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("save");
        let game = game()?;
        let mut old: Envelope =
            serde_json::from_slice(include_bytes!("../tests/fixtures/save-v1.json"))?;
        old.schema_version = 0;
        let root_data = old.data.as_object_mut().unwrap();
        root_data.remove("anchors");
        let p = root_data["progress"].as_object_mut().unwrap();
        let point = p.remove("position").unwrap();
        p.insert("player_position".into(), point);
        let bytes = reseal(&mut old)?;
        fs::write(&path, &bytes)?;
        let (restored, report) = read_with_report(&root(), &path)?;
        assert_eq!(restored.tick(), 152);
        assert_eq!(report["migrated_from"], 0);
        assert_eq!(fs::read(&path)?, bytes);
        write(&restored, &path)?;
        old.schema_version = VERSION + 1;
        let future = reseal(&mut old)?;
        fs::write(&path, &future)?;
        assert!(
            read(&root(), &path)
                .err()
                .unwrap()
                .to_string()
                .contains("E_VERSION")
        );
        assert!(write(&game, &path).is_err());
        assert_eq!(fs::read(&path)?, future);
        let future = br#"{"schema_version":9,"new_data_layout":true}"#;
        fs::write(&path, future)?;
        assert!(
            read(&root(), &path)
                .err()
                .unwrap()
                .to_string()
                .contains("E_VERSION")
        );
        assert!(write(&game, &path).is_err());
        assert_eq!(fs::read(&path)?, future);
        Ok(())
    }

    #[test]
    fn syntactically_intact_but_invalid_state_is_rejected() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("save");
        let mut game = game()?;
        game.step(&inputs()?[0])?;
        for (pointer, bad) in [
            ("/progress/flags/victory", json!(true)),
            ("/progress/inventory/key", json!(2)),
            ("/progress/position/0", json!(2.)),
            ("/progress/clips", json!({"missing":["unknown",1]})),
            ("/progress/traversing", json!({"missing":"forward"})),
            ("/progress/locomotion/cursor", json!(255)),
            ("/assets/hero", json!("another")),
            ("/project_revision", json!("stale")),
            ("/scene_revision", json!("old")),
            ("/simulation/state/previous_input/movement/0", json!(2.)),
            ("/simulation/tick", json!(999)),
            ("/entities/0/parent", json!("missing")),
        ] {
            let mut bad_save = Save::encode(&game)?;
            *bad_save.data.pointer_mut(pointer).unwrap() = bad;
            fs::write(&path, reseal(&mut bad_save)?)?;
            assert!(read(&root(), &path).is_err(), "{pointer}");
        }
        Ok(())
    }
}
