//! Layered scene documents. Every load or edit builds a private World before
//! publication. Nested part IDs are qualified as instance/child/grandchild.
pub mod bindings;
mod resolve;
pub use resolve::validate_prefabs;
mod schema;
use anyhow::{Context, Result, ensure};
use ronin_world::{EntityId, World, registry};
pub use schema::schemas;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};

type Components = BTreeMap<String, Value>;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub scene_id: String,
    pub entities: Vec<Entity>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Prefab {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub prefab_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    #[serde(default)]
    pub components: Components,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Entity>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab: Option<String>,
    #[serde(default)]
    pub components: Components,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Entity>,
}

pub struct Resolved {
    pub world: World,
    pub origins: Value,
    pub scene_id: String,
    pub migrated: Vec<String>,
    root: PathBuf,
    scene: Scene,
    undo: VecDeque<Revision>,
}

struct Revision {
    world: World,
    origins: Value,
    migrated: Vec<String>,
    scene: Scene,
}

pub fn load(root: &Path, name: &str) -> Result<Resolved> {
    let mut resolver = resolve::Resolver::new(root)?;
    let scene = resolver.scene(name)?;
    resolver.build(scene)
}

fn remap(row: &mut Entity, from: &str, to: &str) {
    for (ty, data) in &mut row.components {
        if let Some(fields) = registry()[ty]["references"].as_object() {
            for (key, kind) in fields {
                if kind == "entity"
                    && let Some(target) = data[key].as_str()
                    && let Some(tail) = target.strip_prefix(from)
                    && (tail.is_empty() || tail.starts_with('/'))
                {
                    data[key] = json!(format!("{to}{tail}"));
                }
            }
        }
    }
    for child in &mut row.children {
        remap(child, from, to);
    }
}

impl Resolved {
    /// Editable document, preserving inheritance instead of flattening defaults.
    pub fn document(&self) -> &Scene {
        &self.scene
    }

    fn swap(&mut self, mut candidate: Self) {
        std::mem::swap(&mut self.undo, &mut candidate.undo);
        let old = std::mem::replace(self, candidate);
        if self.undo.len() >= 32 {
            self.undo.pop_front();
        }
        self.undo.push_back(Revision {
            world: old.world,
            origins: old.origins,
            migrated: old.migrated,
            scene: old.scene,
        });
    }

    fn edit(&mut self, candidate: Scene) -> Result<()> {
        let next = resolve::Resolver::new(&self.root)?.build(candidate)?;
        self.swap(next);
        Ok(())
    }

    /// Explicitly reload both the scene file and its referenced prefabs.
    pub fn reload(&mut self) -> Result<()> {
        let next = load(&self.root, &self.scene_id)?;
        self.swap(next);
        Ok(())
    }

    /// Duplicate a top-level instance, including overrides on nested children.
    pub fn duplicate(&mut self, id: &str, new_id: &str) -> Result<()> {
        let mut doc = self.scene.clone();
        let mut copy = doc
            .entities
            .iter()
            .find(|r| r.id == id)
            .context("E_ENTITY: missing instance")?
            .clone();
        copy.id = new_id.into();
        remap(&mut copy, id, new_id);
        doc.entities.push(copy);
        self.edit(doc)
    }

    /// Write an instance override, keeping the existing local transform.
    pub fn reparent(&mut self, id: &str, parent: Option<&str>) -> Result<()> {
        ensure!(
            self.world.contains(&EntityId::from(id)),
            "E_ENTITY: missing part {id}"
        );
        let mut doc = self.scene.clone();
        let mut parts = id.split('/');
        let root = parts.next().unwrap();
        let mut row = doc
            .entities
            .iter_mut()
            .find(|r| r.id == root)
            .context("E_ENTITY: missing instance")?;
        for part in parts {
            let idx = row
                .children
                .iter()
                .position(|r| r.id == part)
                .unwrap_or_else(|| {
                    row.children.push(Entity {
                        id: part.into(),
                        ..Default::default()
                    });
                    row.children.len() - 1
                });
            row = &mut row.children[idx];
        }
        row.components
            .insert("Parent".into(), json!({"entity":parent}));
        self.edit(doc)
    }

    pub fn undo(&mut self) -> Result<()> {
        let old = self
            .undo
            .pop_back()
            .context("E_UNDO: no previous revision")?;
        self.world = old.world;
        self.origins = old.origins;
        self.migrated = old.migrated;
        self.scene = old.scene;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
