//! Replay v1 is an input log. Recover by replaying the prefix from the same
//! initial world. No serialized VM heaps, physics caches or untrusted checkpoints.
pub mod diagnosis;
mod identity;

use anyhow::{Context, Result, ensure};
use identity::{Header, header};
use ronin_core::InputFrame;
use ronin_game::Game;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub const MAX_TICKS: u64 = 360_000;
const MAX_BYTES: u64 = 128 << 20;
const VERSION: u32 = 1;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Marker {
    tick: u64,
    #[schemars(length(min = 1, max = 256))]
    label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    #[schemars(with = "Header")]
    pub header: Value,
    #[schemars(length(max = 360000))]
    pub inputs: Vec<InputFrame>,
    #[schemars(with = "Vec<Marker>")]
    pub markers: Vec<Value>,
    /// Enter the named scene immediately before the given global tick.
    pub scenes: BTreeMap<u64, String>,
    /// Scene entries caused by input. Unlike explicit change(), these keep the global clock.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub routed: BTreeMap<u64, String>,
    /// Authoritative simulation digest after each tick, starting at one.
    pub digests: BTreeMap<u64, String>,
}

fn scene_id(scene: &str) -> Result<()> {
    ensure!(
        !scene.is_empty()
            && scene
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
        "E_REPLAY: invalid scene ID"
    );
    Ok(())
}

fn label_ok(label: &str) -> bool {
    !label.trim().is_empty() && label.chars().count() <= 256 && !label.chars().any(char::is_control)
}

impl Replay {
    pub fn new(root: &Path, game: &Game) -> Result<Self> {
        ensure!(game.tick() == 0, "E_REPLAY: recording requires tick zero");
        scene_id(&game.scene)?;
        Ok(Self {
            schema_version: VERSION,
            header: header(root, game)?,
            inputs: Vec::new(),
            markers: Vec::new(),
            scenes: BTreeMap::new(),
            routed: BTreeMap::new(),
            digests: BTreeMap::new(),
        })
    }

    /// Return the scene and local tick reached *after* this global tick.
    fn cursor(&self, tick: u64) -> Result<(&str, u64)> {
        let (scene, local) = self.origin(tick)?;
        let route = self
            .routed
            .range(..=tick)
            .next_back()
            .filter(|(start, _)| **start > tick - local);
        Ok((route.map_or(scene, |(_, name)| name.as_str()), local))
    }

    fn origin(&self, tick: u64) -> Result<(&str, u64)> {
        if let Some((&start, scene)) = self.scenes.range(..=tick).next_back() {
            Ok((scene, tick - start + 1))
        } else {
            Ok((
                self.header["scene"]
                    .as_str()
                    .context("E_REPLAY: missing scene")?,
                tick,
            ))
        }
    }

    fn seed(&self) -> Result<u64> {
        self.header["seed"]
            .as_u64()
            .context("E_REPLAY: missing seed")
    }

    fn position(&self, game: &Game, tick: u64, cross: bool) -> Result<()> {
        let (scene, local) = self.cursor(tick)?;
        ensure!(
            game.scene == scene && game.tick() == local && game.seed == self.seed()?,
            "E_REPLAY_SEQUENCE: expected {scene} local tick {local} at global tick {tick}"
        );
        ensure!(
            cross || self.header["project_revision"] == game.project.revision,
            "E_REPLAY_INCOMPATIBLE: project changed at tick {tick}"
        );
        Ok(())
    }

    pub fn push(&mut self, input: &InputFrame, game: &Game) -> Result<()> {
        let tick = self.inputs.len() as u64 + 1;
        ensure!(tick <= MAX_TICKS, "E_LIMIT: replay tick cap {MAX_TICKS}");
        input.validate()?;
        let before = self.cursor(tick)?.0;
        if before != game.scene {
            ensure!(
                !self.scenes.contains_key(&tick)
                    && game.project.routes.iter().any(|(name, route)| {
                        route.from == before
                            && route.to == game.scene
                            && input.held.contains(name)
                            && self
                                .inputs
                                .last()
                                .is_none_or(|last| !last.held.contains(name))
                    }),
                "E_REPLAY_SEQUENCE: unexpected transition"
            );
            self.routed.insert(tick, game.scene.clone());
        }
        if let Err(error) = self.position(game, tick, false) {
            self.routed.remove(&tick);
            return Err(error);
        }
        self.inputs.push(input.clone());
        self.digests.insert(tick, game.sim.digest().to_owned());
        Ok(())
    }

    pub fn mark(&mut self, label: &str) -> Result<()> {
        ensure!(label_ok(label), "E_REPLAY: invalid marker label");
        self.markers
            .push(json!({"tick":self.inputs.len(), "label":label}));
        Ok(())
    }

    /// The caller must open the scene with the initial seed before the next step.
    pub fn change(&mut self, scene: &str) -> Result<()> {
        scene_id(scene)?;
        let tick = self.inputs.len() as u64 + 1;
        ensure!(
            tick <= MAX_TICKS && !self.scenes.contains_key(&tick),
            "E_REPLAY_SEQUENCE: invalid scene change at tick {tick}"
        );
        self.scenes.insert(tick, scene.to_owned());
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == VERSION,
            "E_VERSION: replay {}",
            self.schema_version
        );
        Header::deserialize(&self.header).context("E_REPLAY: invalid header")?;
        scene_id(self.header["scene"].as_str().context("E_REPLAY: scene")?)?;
        let len = self.inputs.len() as u64;
        ensure!(len <= MAX_TICKS, "E_LIMIT: replay tick cap {MAX_TICKS}");
        ensure!(
            self.digests.len() == self.inputs.len(),
            "E_REPLAY: incomplete digests"
        );
        for ((&tick, hash), expected) in self.digests.iter().zip(1..=len) {
            ensure!(
                tick == expected && blake3::Hash::from_hex(hash).is_ok(),
                "E_REPLAY: invalid digest at tick {expected}"
            );
        }
        for input in &self.inputs {
            input.validate()?;
        }
        for (&tick, scene) in &self.routed {
            ensure!(
                (1..=len).contains(&tick) && !self.scenes.contains_key(&tick),
                "E_REPLAY: invalid route tick {tick}"
            );
            scene_id(scene)?;
        }
        for (&tick, scene) in &self.scenes {
            ensure!(
                (1..=len).contains(&tick),
                "E_REPLAY: invalid scene tick {tick}"
            );
            scene_id(scene)?;
        }
        for row in &self.markers {
            let marker = Marker::deserialize(row).context("E_REPLAY: invalid marker")?;
            ensure!(
                marker.tick <= len && label_ok(&marker.label),
                "E_REPLAY: invalid marker"
            );
        }
        Ok(())
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(dir)?;
        let mut new = NamedTempFile::new_in(dir)?;
        {
            let mut writer = BufWriter::new(&mut new);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
        }
        ensure!(
            new.as_file().metadata()?.len() <= MAX_BYTES,
            "E_LIMIT: replay file"
        );
        new.as_file().sync_all()?;
        new.persist(path)?;
        #[cfg(unix)]
        File::open(dir)?.sync_all()?;
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        ensure!(
            meta.is_file() && meta.len() <= MAX_BYTES,
            "E_LIMIT: invalid replay file"
        );
        let file = File::open(path)?;
        let replay: Self = serde_json::from_reader(BufReader::new(file.take(MAX_BYTES + 1)))
            .context("E_REPLAY: invalid file")?;
        replay.validate()?;
        Ok(replay)
    }

    /// Explicit cross-revision runs keep the same initial scene and seed but do
    /// not claim identity with the recorded build or its subsequent digests.
    pub fn start(&self, root: &Path, cross: bool) -> Result<Game> {
        self.validate()?;
        let game = Game::open(root, self.cursor(0)?.0, self.seed()?)?;
        if !cross {
            let active = header(root, &game)?;
            if active != self.header {
                let key = active
                    .as_object()
                    .unwrap()
                    .iter()
                    .find(|(k, v)| self.header[k.as_str()] != **v)
                    .map_or("header", |(k, _)| k.as_str());
                anyhow::bail!("E_REPLAY_INCOMPATIBLE: {key} differs");
            }
        }
        Ok(game)
    }

    /// One explicit step, including while the real-time clock is paused.
    pub fn advance(&self, root: &Path, game: &mut Game, tick: u64, cross: bool) -> Result<()> {
        ensure!(
            (1..=self.inputs.len() as u64).contains(&tick),
            "E_REPLAY_SEQUENCE: tick {tick}"
        );
        self.position(game, tick - 1, cross)?;
        let input = &self.inputs[tick as usize - 1];
        if let Some(scene) = self.scenes.get(&tick) {
            scene_id(scene)?;
            let mut next = Game::open(root, scene, self.seed()?)?;
            ensure!(
                cross || self.header["project_revision"] == next.project.revision,
                "E_REPLAY_INCOMPATIBLE: scene change at tick {tick}"
            );
            next.sim.set_paused(game.sim.paused());
            next.step(input)?;
            *game = next;
        } else {
            game.step(input)?;
        }
        self.position(game, tick, cross)?;
        if !cross {
            let expected = self
                .digests
                .get(&tick)
                .context("E_REPLAY: missing digest")?;
            let actual = game.sim.digest();
            ensure!(
                expected == actual,
                "E_REPLAY_DIVERGENCE: tick {tick}, expected {expected}, got {actual}"
            );
        }
        Ok(())
    }

    /// Re-execute exactly `tick` steps. Rapier does not expose every persistent
    /// contact through this runtime, so all seeks use the origin.
    pub fn seek(&self, root: &Path, tick: u64, cross: bool) -> Result<Game> {
        ensure!(
            tick <= self.inputs.len() as u64,
            "E_REPLAY_SEQUENCE: tick {tick}"
        );
        let mut game = self.start(root, cross)?;
        for n in 1..=tick {
            self.advance(root, &mut game, n, cross)?;
        }
        Ok(game)
    }

    /// Start a separate recording from the prefix through `tick` inclusive.
    pub fn branch(&self, tick: u64) -> Result<Self> {
        ensure!(
            tick <= self.inputs.len() as u64,
            "E_REPLAY_SEQUENCE: tick {tick}"
        );
        let mut prefix = self.clone();
        prefix.inputs.truncate(tick as usize);
        prefix
            .markers
            .retain(|m| m["tick"].as_u64().is_some_and(|t| t <= tick));
        prefix.scenes.retain(|&t, _| t <= tick);
        prefix.routed.retain(|&t, _| t <= tick);
        prefix.digests.retain(|&t, _| t <= tick);
        prefix.validate()?;
        Ok(prefix)
    }
}

#[cfg(test)]
mod tests;
