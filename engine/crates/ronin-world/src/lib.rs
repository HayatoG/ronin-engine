//! A headless ECS with persistent identifiers. Commands are ordered, but parent
//! and entity references are resolved at the end of a batch. A despawn requires
//! removing or redirecting all of its incoming references in the same batch.
//! Reparenting preserves local TRS. World transforms can include shear.
mod components;
pub use components::registry;
mod transaction;

use anyhow::{Context, Result, ensure};
use bevy_ecs::prelude::{Component, Entity, World as Ecs};
use glam::{Mat4, Quat, Vec3};
pub use ronin_core::EntityId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Copy, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Transform {
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: [0.; 3],
            rotation_xyzw: [0., 0., 0., 1.],
            scale: [1.; 3],
        }
    }
}

impl Transform {
    fn canonical(mut self) -> Result<Self> {
        let q = Quat::from_array(self.rotation_xyzw);
        ensure!(
            self.translation.iter().all(|x| x.is_finite())
                && self.scale.iter().all(|x| x.is_finite() && *x != 0.)
                && (q.length_squared() - 1.).abs() <= 1e-4,
            "E_TRANSFORM: finite TRS with unit rotation and nonzero scale required"
        );
        // Pick a single sign for q and -q and normalize signed zero. The
        // matrix path normalizes once, avoiding drift on snapshot reloads.
        if self
            .rotation_xyzw
            .iter()
            .rev()
            .find(|&&n| n != 0.)
            .is_some_and(|&n| n < 0.)
        {
            self.rotation_xyzw = self.rotation_xyzw.map(|x| -x);
        }
        for x in self.translation.iter_mut().chain(&mut self.rotation_xyzw) {
            if *x == 0. {
                *x = 0.;
            }
        }
        Ok(self)
    }
    pub fn matrix(self) -> Result<Mat4> {
        let t = self.canonical()?;
        Ok(Mat4::from_scale_rotation_translation(
            t.scale.into(),
            Quat::from_array(t.rotation_xyzw).normalize(),
            t.translation.into(),
        ))
    }
}

/// The authoritative component of an ECS entity. No transient handle leaks
/// into serialized values, and derived matrices live in a separate component.
#[derive(Component, Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spawn {
    pub id: EntityId,
    #[serde(default)]
    pub parent: Option<EntityId>,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default)]
    pub components: BTreeMap<String, Value>,
}

impl Spawn {
    fn references(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.parent
            .iter()
            .cloned()
            .chain(self.components.iter().flat_map(|(name, data)| {
                registry()[name]["references"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(_, kind)| **kind == "entity")
                    .filter_map(move |(field, _)| data[field].as_str().map(EntityId::from))
            }))
    }

    fn keys(&self) -> impl Iterator<Item = &str> {
        std::iter::once("Transform")
            .chain(self.parent.as_ref().map(|_| "Parent"))
            .chain(self.components.keys().map(String::as_str))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub enum Command {
    Spawn(Spawn),
    SetTransform(EntityId, Transform),
    Reparent(EntityId, Option<EntityId>),
    SetComponent(EntityId, String, Value),
    RemoveComponent(EntityId, String),
    Despawn(EntityId),
}

#[derive(Component, Copy, Clone, Debug)]
struct Global {
    matrix: Mat4,
    depth: usize,
}

#[derive(Default)]
pub struct World {
    prefix: std::sync::OnceLock<ronin_core::PairPrefix>,
    ecs: Ecs,
    ids: BTreeMap<EntityId, Entity>,
    children: BTreeMap<EntityId, BTreeSet<EntityId>>,
    incoming: BTreeMap<EntityId, BTreeSet<EntityId>>,
    index: BTreeMap<String, BTreeSet<EntityId>>,
    commands: Vec<Command>,
    updated: Vec<EntityId>,
}

impl World {
    pub fn queue(&mut self, cmd: Command) {
        self.commands.push(cmd);
    }
    /// On failure the whole pending batch is discarded. No active state changes.
    pub fn flush(&mut self) -> Result<()> {
        let commands = std::mem::take(&mut self.commands);
        if commands.is_empty() {
            self.updated.clear();
            return Ok(());
        }
        let ready = transaction::prepare(self, commands)?;
        self.prefix.take();
        ready.publish(self);
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    pub fn contains(&self, id: &EntityId) -> bool {
        self.ids.contains_key(id)
    }
    pub fn updated(&self) -> &[EntityId] {
        &self.updated
    }
    pub fn registry(&self) -> &'static Value {
        registry()
    }
    pub fn query(&self, name: &str) -> Result<Vec<EntityId>> {
        ensure!(
            registry().get(name).is_some(),
            "E_COMPONENT: unknown {name}"
        );
        Ok(self
            .index
            .get(name)
            .into_iter()
            .flatten()
            .cloned()
            .collect())
    }
    fn get<T: Component>(&self, id: &EntityId) -> Result<&T> {
        self.ids
            .get(id)
            .and_then(|&entity| self.ecs.get::<T>(entity))
            .with_context(|| format!("E_ENTITY: unknown entity {id}"))
    }
    pub fn entity(&self, id: &EntityId) -> Result<&Spawn> {
        self.get(id)
    }
    pub fn component(&self, id: &EntityId, name: &str) -> Result<&Value> {
        self.entity(id)?
            .components
            .get(name)
            .with_context(|| format!("E_COMPONENT: missing {name} on {id}"))
    }
    pub fn transform(&self, id: &EntityId) -> Result<Transform> {
        Ok(self.entity(id)?.transform)
    }
    pub fn global(&self, id: &EntityId) -> Result<Mat4> {
        Ok(self.get::<Global>(id)?.matrix)
    }
    pub fn local_to_world(&self, id: &EntityId, point: Vec3) -> Result<Vec3> {
        let p = self.global(id)?.transform_point3(point);
        ensure!(p.is_finite(), "E_TRANSFORM: invalid world point");
        Ok(p)
    }
    pub fn world_to_local(&self, id: &EntityId, point: Vec3) -> Result<Vec3> {
        let p = self.global(id)?.inverse().transform_point3(point);
        ensure!(p.is_finite(), "E_TRANSFORM: invalid local point");
        Ok(p)
    }
    fn state(&self, authoritative: bool) -> Value {
        let mut visual_only = BTreeSet::new();
        if authoritative {
            // Drop presentation-only entities unless simulation state depends
            // on them, including via a chain of parent relationships.
            for name in ["Camera", "Light"] {
                for id in self.index.get(name).into_iter().flatten() {
                    let row = self.entity(id).unwrap();
                    if row
                        .components
                        .keys()
                        .all(|n| registry()[n]["visual"] == true)
                    {
                        visual_only.insert(id);
                    }
                }
            }
            let mut pending = visual_only
                .iter()
                .copied()
                .filter(|id| {
                    self.incoming
                        .get(*id)
                        .into_iter()
                        .flatten()
                        .any(|user| !visual_only.contains(user))
                })
                .collect::<Vec<_>>();
            while let Some(id) = pending.pop() {
                if visual_only.remove(id)
                    && let Some(parent) = &self.entity(id).unwrap().parent
                {
                    pending.push(parent);
                }
            }
        }
        let entities = self
            .ids
            .iter()
            .filter(|(id, _)| !visual_only.contains(*id))
            .map(|(_, &e)| {
                let obj = self.ecs.get::<Spawn>(e).unwrap();
                let mut fields = json!(obj);
                if authoritative {
                    fields["components"]
                        .as_object_mut()
                        .unwrap()
                        .retain(|name, _| registry()[name]["authoritative"] == true);
                }
                fields
            })
            .collect::<Vec<_>>();
        let mut snapshot = json!({"schema_version":1});
        snapshot["entities"] = Value::Array(entities);
        snapshot
    }
    pub fn snapshot(&self) -> Value {
        self.state(false)
    }
    pub fn authoritative(&self) -> Value {
        self.state(true)
    }
    /// The only write barrier is a successful flush of a nonempty command
    /// buffer. Queued commands are deliberately absent from this projection.
    pub fn digest_with(&self, payload: &str) -> Result<String> {
        if let Some(prefix) = self.prefix.get() {
            return prefix.with_str(payload);
        }
        let prefix = ronin_core::PairPrefix::new(&self.authoritative())?;
        let digest = prefix.with_str(payload)?;
        let _ = self.prefix.set(prefix);
        Ok(digest)
    }
    /// Recreate private storage by stable ID. Pending work remains deferred.
    pub fn fork(&self) -> Result<Self> {
        let mut copy = Self::default();
        for id in self.ids.keys() {
            copy.queue(Command::Spawn(self.entity(id)?.clone()));
        }
        copy.flush()?;
        copy.commands.clone_from(&self.commands);
        copy.updated.clone_from(&self.updated);
        Ok(copy)
    }
}

#[cfg(test)]
mod tests;
