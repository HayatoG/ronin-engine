//! Transactional asset replacement for the fixed and kinematic bodies in Level.
//! All fallible work runs on private candidates. A renderer can return its own
//! prepared frame or GPU resources without introducing a GPU dependency here.
use crate::{Game, level::Level};
use anyhow::{Context, Result, ensure};
use ronin_assets::{AssetDiff, PreparedAsset, Registry};
use ronin_core::{EntityId, InputFrame, PartId, RevisionId, digest};
use ronin_project::Project;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Anchors = BTreeMap<EntityId, BTreeSet<PartId>>;

pub struct LiveSwap {
    basis: String,
    project: Project,
    level: Level,
    scene_revision: String,
    diff: AssetDiff,
}

impl LiveSwap {
    /// Planned activation is the next fixed tick, subject to revalidation.
    pub fn diff(&self) -> &AssetDiff {
        &self.diff
    }
}

impl Game {
    /// Declare an application dependency on a stable asset part of this ECS
    /// instance, for example an attached object or a material override.
    pub fn bind_part(&mut self, entity: EntityId, part: PartId) -> Result<()> {
        let logical = self.world().component(&entity, "Renderable")?["asset"]
            .as_str()
            .context("E_REFERENCE: missing renderable asset")?;
        ensure!(
            self.project
                .assets
                .get(logical)
                .is_some_and(|a| a.bindings.contains_key(&part)),
            "E_PART: {entity}/{part}"
        );
        self.level.anchors.entry(entity).or_default().insert(part);
        Ok(())
    }

    fn swap_basis(&self) -> Result<String> {
        let revisions = self
            .project
            .assets
            .iter()
            .map(|(id, a)| (id, &a.revision))
            .collect::<Vec<_>>();
        digest(&(
            self.tick(),
            &self.project.revision,
            &self.scene_revision,
            self.sim.digest(),
            &self.state,
            &self.level.anchors,
            revisions,
        ))
    }

    /// Validate an asset prepared off-thread against every live instance.
    /// Never replace the active project, ECS or collision world while staging.
    pub fn stage_asset(&self, asset: PreparedAsset, expected: &RevisionId) -> Result<LiveSwap> {
        let id = asset.asset_id.0.clone();
        let current = self
            .project
            .assets
            .get(&id)
            .with_context(|| format!("E_REFERENCE: missing asset {id}"))?;
        ensure!(current.revision == *expected, "E_REVISION_CONFLICT: {id}");
        let mut registry = Registry::default();
        let handle = registry.insert(current.clone())?;
        for entity in self.world().query("Renderable")? {
            let components = &self.world().entity(&entity)?.components;
            if components["Renderable"]["asset"] != id {
                continue;
            }
            let mut anchors = self.level.anchors.get(&entity).cloned().unwrap_or_default();
            let authored = components.get("Animator").and_then(|a| a["clip"].as_str());
            let playing = self
                .state
                .clips
                .get(&entity.0)
                .map(|(clip, _)| clip.as_str());
            for name in authored.into_iter().chain(playing) {
                let previous = current
                    .bundle
                    .clips
                    .iter()
                    .find(|clip| clip.id == name)
                    .context("E_REFERENCE: previous clip")?;
                ensure!(
                    asset.bundle.clips.iter().any(|clip| clip.id == name),
                    "E_CLIP_IN_USE: {entity}/{name}"
                );
                for track in &previous.tracks {
                    anchors.insert(current.bundle.nodes[track.node].id.clone().into());
                }
            }
            registry.bind(handle, entity, anchors.into_iter().collect())?;
        }
        let plan = registry.stage(asset)?;
        let tick = self
            .tick()
            .checked_add(1)
            .context("E_LIMIT: activation tick")?;
        let mut diff = registry.commit_at_tick(plan, tick)?;
        let mut project = self.project.clone();
        project
            .assets
            .insert(id.clone(), registry.get(diff.handle)?.clone());
        project.revision = digest(&(&project.revision, &id, &diff.revision, &diff.content_hash))?;
        let scene_revision = digest(&(&self.scene_revision, &project.revision))?;
        let mut level = Level::new(self.world(), &project.assets)?;
        level.anchors.clone_from(&self.level.anchors);
        level.restore_pose(&self.state, self.tick())?;
        diff.validations
            .extend(["ecs_instances", "active_clips", "physics_pose"]);
        Ok(LiveSwap {
            basis: self.swap_basis()?,
            project,
            level,
            scene_revision,
            diff,
        })
    }

    /// Advance the candidate through exactly one normal game tick. The
    /// renderer stages resources from the same world used for physics.
    /// Returning an error keeps the previous tick, simulation and assets.
    pub fn apply_asset<T>(
        &mut self,
        plan: LiveSwap,
        input: &InputFrame,
        prepare: impl FnOnce(&Game) -> Result<T>,
    ) -> Result<(AssetDiff, T)> {
        ensure!(
            plan.basis == self.swap_basis()?,
            "E_STALE_PLAN: live state changed"
        );
        let mut next = Game {
            timings: Default::default(),
            vm: super::script::load(&plan.project)?,
            project: plan.project,
            scene: self.scene.clone(),
            level: plan.level,
            state: self.state.clone(),
            sim: self.sim.fork()?,
            seed: self.seed,
            scene_revision: plan.scene_revision,
        };
        next.step(input)?;
        ensure!(
            next.tick() == plan.diff.tick,
            "E_STALE_PLAN: activation tick"
        );
        let resources = prepare(&next)?;
        *self = next;
        Ok((plan.diff, resources))
    }
}

/// Build the replacement for a committed tick, preserving transient component
/// removals (e.g. collected objects) and the controller's displacement from
/// the authored spawn. The caller publishes after its durable transaction.
impl Game {
    pub fn edited(
        &self,
        old_root: &std::path::Path,
        root: &std::path::Path,
        project: Project,
    ) -> Result<Self> {
        use ronin_world::Command;
        ensure!(
            project.id == self.project.id
                && project.script_source_hash == self.project.script_source_hash,
            "E_STALE_PLAN: project or gameplay code changed"
        );
        let previous = ronin_scene::load(old_root, &self.scene)?;
        let mut next = Game::from_project(root, project, &self.scene, self.seed)?;
        let mut world = next.world().fork()?;
        let mut progress = self.state.clone();
        progress.clear_events();
        let player = EntityId::from("player");
        ensure!(
            self.tick() == 0 || world.contains(&player) == self.world().contains(&player),
            "E_ENTITY_IN_USE: changed the active player"
        );
        for id in previous.world.query("Transform")? {
            if !world.contains(&id) || !self.world().contains(&id) {
                continue;
            }
            let before = previous.world.entity(&id)?;
            let active = self.world().entity(&id)?;
            let fresh = next.world().entity(&id)?;
            if id == player && self.tick() > 0 && before.transform == fresh.transform {
                world.queue(Command::SetTransform(id.clone(), active.transform));
            }
            for key in ["Renderable", "Animator", "Interaction", "InteractionPolicy"] {
                if before.components.contains_key(key)
                    && !active.components.contains_key(key)
                    && fresh.components.contains_key(key)
                {
                    world.queue(Command::RemoveComponent(id.clone(), key.into()));
                }
            }
        }
        world.flush()?;
        if world.contains(&player) {
            progress.position = world.transform(&player)?.translation;
        }
        for (entity, parts) in &self.level.anchors {
            for part in parts {
                next.bind_part(entity.clone(), part.clone())
                    .with_context(|| format!("E_PART_IN_USE: {entity}/{part}"))?;
            }
        }
        for (entity, (name, _)) in &progress.clips {
            let render = world.component(&entity.as_str().into(), "Renderable")?;
            let asset = render["asset"]
                .as_str()
                .and_then(|id| next.project.assets.get(id))
                .context("E_CLIP_IN_USE: missing instance")?;
            ensure!(
                asset.bundle.clips.iter().any(|v| &v.id == name),
                "E_CLIP_IN_USE: {entity}/{name}"
            );
        }
        if progress
            .target
            .as_ref()
            .is_some_and(|v| !world.contains(&v.as_str().into()))
        {
            progress.target = None;
        }
        let mut level = Level::new(&world, &next.project.assets)?;
        level.anchors = next.level.anchors;
        progress.traversing.retain(|id, _| {
            let id = EntityId(id.clone());
            world.component(&id, "Passage").is_ok()
                && world.global(&id).ok() == self.world().global(&id).ok()
        });
        progress.project(&world, self.tick())?;
        level.restore_pose(&progress, self.tick())?;
        next.level = level;
        next.state = progress;
        next.sim = self.sim.reconcile(
            world,
            serde_json::json!({"revision":next.scene_revision,"game":next.state}),
        )?;
        Ok(next)
    }
}
