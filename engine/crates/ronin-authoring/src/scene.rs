//! Declarative edits on a private authoring checkout. Always store the local
//! layer, never the fully resolved world. Project-wide asset / clip checks and
//! publication belong to the enclosing authoring transaction.
mod draft;

use anyhow::{Context, Result, ensure};
use ronin_scene::{Entity, Prefab, Resolved, Scene};
use ronin_world::registry;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Operation {
    #[serde(rename = "scene.create")]
    SceneCreate { scene: Scene },
    #[serde(rename = "entity.create")]
    EntityCreate { scene: String, entity: Entity },
    #[serde(rename = "entity.delete")]
    EntityDelete { scene: String, entity_id: String },
    /// Duplicate a top-level instance, remapping references into its subtree.
    #[serde(rename = "entity.duplicate")]
    EntityDuplicate {
        scene: String,
        entity_id: String,
        new_id: String,
    },
    /// Retain local TRS. Use an explicit null parent to detach the entity.
    #[serde(rename = "entity.reparent")]
    EntityReparent {
        scene: String,
        entity_id: String,
        #[serde(alias = "parent_id", deserialize_with = "Option::deserialize")]
        #[schemars(schema_with = "nullable_parent")]
        parent: Option<String>,
    },
    /// JSON Merge Patch on local fields. Null removes a local field override.
    #[serde(rename = "component.set")]
    ComponentSet {
        scene: String,
        entity_id: String,
        component: String,
        value: Value,
    },
    /// Drop the component from this layer, exposing any inherited value.
    #[serde(rename = "component.remove")]
    ComponentRemove {
        scene: String,
        entity_id: String,
        component: String,
    },
    #[serde(rename = "prefab.create")]
    PrefabCreate { prefab: Prefab },
    #[serde(rename = "prefab.set")]
    PrefabSet {
        prefab_id: String,
        component: String,
        value: Value,
    },
    #[serde(rename = "asset.bind")]
    AssetBind {
        scene: String,
        entity_id: String,
        asset_id: String,
    },
}

// The field must be present even when the intended new parent is null.
fn nullable_parent(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    Option::<String>::json_schema(generator)
}

fn patch(components: &mut BTreeMap<String, Value>, name: &str, patch: &Value) -> Result<()> {
    let fields = registry()
        .get(name)
        .and_then(|spec| spec["editable"].as_array())
        .with_context(|| format!("E_COMPONENT: unknown {name}"))?;
    let updates = patch
        .as_object()
        .context("E_COMPONENT: expected a field patch object")?;
    let local = components
        .entry(name.into())
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("E_COMPONENT: malformed local component")?;
    // Registered fields are scalar, nullable or fixed vectors. Arrays are
    // replaced as a whole. Unknown fields are forbidden even on deletion.
    for (key, value) in updates {
        ensure!(
            fields.iter().any(|s| s == key),
            "E_COMPONENT: unknown {name}.{key}"
        );
        if value.is_null() {
            local.remove(key);
        } else {
            local.insert(key.clone(), value.clone());
        }
    }
    // An explicit {} installs a component with registry defaults.
    if local.is_empty() && !updates.is_empty() {
        components.remove(name);
    }
    Ok(())
}

/// A resolved child may have no explicit instance layer yet. Only materialize
/// the path after verifying that the complete persistent ID actually exists.
fn instance<'a>(resolved: &Resolved, scene: &'a mut Scene, id: &str) -> Result<&'a mut Entity> {
    ensure!(
        resolved.world.contains(&id.into()),
        "E_ENTITY: missing {id}"
    );
    let mut parts = id.split('/');
    let root = parts.next().unwrap();
    let mut row = scene
        .entities
        .iter_mut()
        .find(|r| r.id == root)
        .context("E_ENTITY: missing instance")?;
    for part in parts {
        let index = row
            .children
            .iter()
            .position(|r| r.id == part)
            .unwrap_or_else(|| {
                row.children.push(Entity {
                    id: part.into(),
                    ..Entity::default()
                });
                row.children.len() - 1
            });
        row = &mut row.children[index];
    }
    Ok(row)
}

fn siblings<'a, 'i>(
    resolved: &Resolved,
    scene: &'a mut Scene,
    id: &'i str,
) -> Result<(&'a mut Vec<Entity>, &'i str)> {
    match id.rsplit_once('/') {
        Some((owner, local)) => Ok((&mut instance(resolved, scene, owner)?.children, local)),
        None => Ok((&mut scene.entities, id)),
    }
}

fn edit(resolved: &mut Resolved, op: &Operation) -> Result<(Scene, Value)> {
    use Operation::*;
    let mut doc = resolved.document().clone();
    let info = match op {
        EntityCreate { entity, .. } => {
            ensure!(
                !resolved.world.contains(&entity.id.as_str().into()),
                "E_ID: duplicate {}",
                entity.id
            );
            let (rows, local) = siblings(resolved, &mut doc, &entity.id)?;
            let mut copy = entity.clone();
            copy.id = local.into();
            rows.push(copy);
            json!({"op":"entity.create","entity_id":entity.id})
        }
        EntityDelete { entity_id, .. } => {
            let (rows, local) = siblings(resolved, &mut doc, entity_id)?;
            let index = rows
                .iter()
                .position(|r| r.id == local)
                .with_context(|| format!("E_ENTITY: no local instance {entity_id}"))?;
            rows.remove(index);
            json!({"op":"entity.delete","entity_id":entity_id})
        }
        EntityDuplicate {
            entity_id, new_id, ..
        } => {
            resolved.duplicate(entity_id, new_id)?;
            doc = resolved.document().clone();
            json!({"op":"entity.duplicate","entity_id":entity_id,"new_id":new_id})
        }
        EntityReparent {
            entity_id, parent, ..
        } => {
            resolved.reparent(entity_id, parent.as_deref())?;
            doc = resolved.document().clone();
            json!({"op":"entity.reparent","entity_id":entity_id,"parent":parent})
        }
        ComponentSet {
            entity_id,
            component,
            value,
            ..
        } => {
            let row = instance(resolved, &mut doc, entity_id)?;
            patch(&mut row.components, component, value)?;
            json!({"op":"component.set","entity_id":entity_id,"component":component})
        }
        ComponentRemove {
            entity_id,
            component,
            ..
        } => {
            let row = instance(resolved, &mut doc, entity_id)?;
            ensure!(
                row.components.remove(component).is_some(),
                "E_COMPONENT: no local {component} on {entity_id}"
            );
            json!({"op":"component.remove","entity_id":entity_id,"component":component})
        }
        AssetBind {
            entity_id,
            asset_id,
            ..
        } => {
            ensure!(
                !asset_id.is_empty()
                    && asset_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
                "E_ID: invalid asset ID"
            );
            let row = instance(resolved, &mut doc, entity_id)?;
            patch(
                &mut row.components,
                "Renderable",
                &json!({"asset":asset_id}),
            )?;
            json!({"op":"asset.bind","entity_id":entity_id,"asset_id":asset_id})
        }
        _ => unreachable!("document operations are dispatched separately"),
    };
    Ok((doc, info))
}

/// Apply one operation to a private staging root. Assets can be created later
/// in the same batch, so the project checks bindings at the final barrier.
pub fn apply(root: &Path, op: &Operation) -> Result<Value> {
    use Operation::*;
    let (kind, id, create) = match op {
        SceneCreate { scene } => ("scene", &scene.scene_id, true),
        PrefabCreate { prefab } => ("prefab", &prefab.prefab_id, true),
        PrefabSet { prefab_id, .. } => ("prefab", prefab_id, false),
        EntityCreate { scene, .. }
        | EntityDelete { scene, .. }
        | EntityDuplicate { scene, .. }
        | EntityReparent { scene, .. }
        | ComponentSet { scene, .. }
        | ComponentRemove { scene, .. }
        | AssetBind { scene, .. } => ("scene", scene, false),
    };
    let draft = draft::Draft::prepare(root, kind, id, create)?;
    let mut report = match op {
        SceneCreate { scene } => {
            draft.write(scene)?;
            json!({"op":"scene.create"})
        }
        PrefabCreate { prefab } => {
            draft.write(prefab)?;
            json!({"op":"prefab.create"})
        }
        PrefabSet {
            component, value, ..
        } => {
            let mut prefab: Prefab = draft.read().context("E_PREFAB: malformed prefab")?;
            patch(&mut prefab.components, component, value)?;
            draft.write(&prefab)?;
            json!({"op":"prefab.set","component":component})
        }
        _ => {
            let mut resolved = ronin_scene::load(draft.root(), id)?;
            let (doc, info) = edit(&mut resolved, op)?;
            draft.write(&doc)?;
            info
        }
    };
    if kind == "scene" {
        let checked = ronin_scene::load(draft.root(), id)?;
        if let EntityDelete { entity_id, .. } = op {
            ensure!(
                !checked.world.contains(&entity_id.as_str().into()),
                "E_ENTITY: cannot delete inherited child {entity_id}"
            );
        }
        report["scene"] = json!(id);
    } else {
        ronin_scene::validate_prefabs(draft.root())?;
        for scene in &draft.scenes {
            ronin_scene::load(draft.root(), scene)?;
        }
        report["prefab_id"] = json!(id);
    }
    report["path"] = json!(draft.publish(root, create)?);
    Ok(report)
}

#[cfg(test)]
mod tests;
