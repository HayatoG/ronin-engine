//! Headless reference game. Every path goes through the same input and
//! fixed-step simulation, including real-time play and scenario verification.
pub mod level;
pub mod live;
mod rules;
pub mod save;
mod script;
mod timings;

use anyhow::{Context, Result, ensure};
use glam::{Quat, Vec2, Vec3};
use level::Level;
use ronin_core::{EntityId, InputFrame};
use ronin_project::Project;
pub use ronin_sim::Simulation;
use ronin_sim::{DT_SECONDS, Phase};
use ronin_world::{Command, World};
pub use rules::{Flags, Inventory, Progress};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub struct Game {
    timings: timings::Timings,
    vm: Option<ronin_script::Vm>,
    pub project: Project,
    pub scene: String,
    pub sim: Simulation,
    pub level: Level,
    pub state: Progress,
    pub seed: u64,
    pub scene_revision: String,
}

impl Game {
    pub fn open(root: &Path, name: &str, seed: u64) -> Result<Self> {
        let project = ronin_project::load_runtime(root)?;
        Self::from_project(root, project, name, seed)
    }
    pub fn from_project(root: &Path, project: Project, name: &str, seed: u64) -> Result<Self> {
        let s = ronin_scene::load(root, name)?;
        let map = ronin_scene::bindings::map(&s, &project.assets)?;
        let scene_revision = ronin_core::digest(&(&project.revision, name, &map))?;
        let level = Level::new(&s.world, &project.assets)?;
        let mut state = Progress::default();
        if s.world.contains(&"player".into()) {
            state.position = s.world.transform(&"player".into())?.translation;
        }
        let sim = Simulation::from_world(seed, s.world)?;
        Ok(Self {
            timings: Default::default(),
            vm: script::load(&project)?,
            project,
            scene: name.into(),
            level,
            state,
            sim,
            seed,
            scene_revision,
        })
    }
    pub fn tick(&self) -> u64 {
        self.sim.tick()
    }
    pub fn world(&self) -> &World {
        self.sim.world()
    }
    pub fn step(&mut self, input: &InputFrame) -> Result<()> {
        let start = Instant::now();
        let mut js = Duration::ZERO;
        let level = &mut self.level;
        let player = EntityId::from("player");
        let mut next = self.state.clone();
        next.events.clear();
        next.event_data.clear();
        let mut delta = Vec3::ZERO;
        let revision = &self.scene_revision;
        let vm = &mut self.vm;
        let project = &self.project;
        let seed = self.seed;
        let simulate = |phase: Phase, c: &mut ronin_sim::TickContext<'_>| -> Result<()> {
            let playable = c.world.contains(&player);
            match phase {
                Phase::PrePhysics if playable => {
                    next.yaw = (next.yaw + input.look[0] * 0.003).rem_euclid(std::f32::consts::TAU);
                    next.pitch = (next.pitch + input.look[1] * 0.003).clamp(-0.95, 0.95);
                    let axes = Vec2::from_array(input.movement).clamp_length_max(1.);
                    delta = Quat::from_rotation_y(-next.yaw)
                        * Vec3::new(axes.x, 0., -axes.y)
                        * 3.
                        * DT_SECONDS;
                    if next.flags.gate_open {
                        next.gate_ticks = (next.gate_ticks + 1).min(60);
                    }
                    if next.flags.chest_open {
                        next.lid_ticks = (next.lid_ticks + 1).min(60);
                    }
                }
                Phase::Physics if playable => {
                    let mut t = c.world.transform(&player)?;
                    let motion = level.move_player(
                        t.translation,
                        delta.to_array(),
                        next.gate_phase(),
                        next.lid_phase(),
                    )?;
                    ensure!(
                        motion.feet.iter().all(|f| f.is_finite()),
                        "E_PHYSICS: non-finite character"
                    );
                    next.position = motion.feet;
                    next.grounded = motion.grounded;
                    next.vertical_velocity = motion.vertical_velocity;
                    next.contacts = motion.contacts.clone();
                    next.contacts.sort();
                    next.contacts.dedup();
                    next.walking = Vec2::new(
                        next.position[0] - t.translation[0],
                        next.position[2] - t.translation[2],
                    )
                    .length()
                        > 1e-5;
                    if next.walking {
                        let facing = (motion.feet[0] - t.translation[0])
                            .atan2(motion.feet[2] - t.translation[2]);
                        t.rotation_xyzw = Quat::from_rotation_y(facing).to_array();
                    }
                    t.translation = next.position;
                    c.queue(Command::SetTransform(player.clone(), t))?;
                    *c.physics() = json!({"position":next.position,"grounded":next.grounded,"contacts":next.contacts,"gate_ticks":next.gate_ticks,"lid_ticks":next.lid_ticks});
                }
                Phase::PostPhysics if playable => {
                    if !next.flags.crossed
                        && next.flags.gate_open
                        && c.world.contains(&"gate_frame".into())
                    {
                        let local = c.world.global(&"gate_frame".into())?.inverse();
                        let gate = local.transform_point3(next.position.into());
                        let prev =
                            local.transform_point3(c.world.transform(&player)?.translation.into());
                        if gate.z >= 0.0 {
                            next.crossing = false;
                        }
                        if prev.z >= 0.0 && gate.z < 0.0 && gate.x.abs() < level.width() * 0.5 {
                            next.crossing = true;
                        }
                        if next.crossing && gate.z < -0.5 {
                            next.flags.crossed = true;
                            next.event("gate_crossed");
                        }
                    }
                    next.target = next.find_target(c.world, level)?;
                    if let Some(engine) = vm.as_mut() {
                        let bridge = Instant::now();
                        script::run(engine, &mut next, c, seed, project)?;
                        js += bridge.elapsed();
                    } else if c.edges.pressed.contains("interact") {
                        let had_key = next.flags.key_taken;
                        next.interact();
                        if next.flags.key_taken && !had_key && c.world.contains(&"key".into()) {
                            c.queue(Command::RemoveComponent("key".into(), "Renderable".into()))?;
                            c.queue(Command::RemoveComponent("key".into(), "Interaction".into()))?;
                        }
                    }
                    for name in &next.events {
                        c.emit(
                            0,
                            player.clone(),
                            name,
                            next.event_data
                                .get(name)
                                .cloned()
                                .unwrap_or_else(|| json!({"target":next.target})),
                        )?;
                        let target = if name == "gate_crossed" {
                            Some("gate_frame")
                        } else {
                            next.target.as_deref()
                        };
                        let position = target
                            .and_then(|id| c.world.global(&id.into()).ok())
                            .map(|m| m.w_axis.truncate().to_array())
                            .unwrap_or(next.position);
                        c.present(
                            0,
                            player.clone(),
                            name,
                            json!({"target":target,"position":position}),
                        )?;
                    }
                }
                Phase::PostPhysics if !playable => {
                    if let Some(engine) = vm.as_mut() {
                        let bridge = Instant::now();
                        script::run(engine, &mut next, c, seed, project)?;
                        js += bridge.elapsed();
                    }
                }
                Phase::Animation if playable => {
                    if let Some(marker) = next.locomotion.advance(next.walking && next.grounded) {
                        c.present(1, player.clone(), marker, json!({"position":next.position}))?;
                    }
                }
                Phase::Commit => {
                    *c.scripts() = json!({"revision":revision,"game":next});
                }
                _ => {}
            }
            Ok(())
        };
        let simulation = match self.sim.step_profiled(input, simulate) {
            Ok(measured) => measured,
            Err(error) => {
                // The ECS, RNG, script state and queues remain at the committed tick.
                // Recover Rapier and discard any VM-local mutations from the failed call.
                let mut restored = Level::new(self.sim.world(), &project.assets)?;
                restored.anchors.clone_from(&level.anchors);
                restored.restore_pose(&self.state)?;
                self.level = restored;
                self.vm = script::load(project)?;
                return Err(error);
            }
        };
        self.state = next;
        self.timings = timings::Timings {
            tick: start.elapsed(),
            simulation,
            js,
        };
        Ok(())
    }
    pub fn snapshot(&self) -> Value {
        let mut snapshot = json!(self.state);
        snapshot["tick"] = json!(self.tick());
        snapshot["digest"] = json!(self.sim.digest());
        snapshot["scene"] = json!(&self.scene);
        snapshot["revision"] = json!(&self.scene_revision);
        snapshot["clear_width_m"] = json!(self.level.width());
        snapshot
    }
    pub fn position(&self, id: &str) -> Result<[f32; 3]> {
        Ok(self
            .world()
            .global(&id.into())
            .context("E_ENTITY: missing target")?
            .w_axis
            .truncate()
            .to_array())
    }
}
