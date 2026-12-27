//! Separate read dependencies from writes. Two readers of the same prefab
//! can coexist. A material/mesh change invalidates edits of its instances.
use crate::{Batch, Operation, scene::Operation as SceneOp};
use anyhow::{Context, Result, ensure};
use ronin_forge_bridge::editor::Operation as Forge;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Key {
    Asset(String),
    Prefab(String),
    Scene(String),
    Entity(String, String),
}
use Key::*;

impl Key {
    fn description(&self) -> Value {
        match self {
            Asset(id) => json!({"kind":"asset","id":id}),
            Prefab(id) => json!({"kind":"prefab","id":id}),
            Scene(id) => json!({"kind":"scene","id":id}),
            Entity(scene, id) => json!({"kind":"entity","scene":scene,"id":id}),
        }
    }
}

type Fields = BTreeMap<String, Value>;
type Links = BTreeSet<Key>;

#[derive(Default)]
struct Row {
    links: Links,
    fields: Fields,
}

fn prefab_refs(doc: &Value, links: &mut Links) {
    for key in ["prefab", "extends", "base"] {
        if let Some(id) = doc[key].as_str() {
            links.insert(Prefab(id.into()));
        }
    }
    if let Some(id) = doc["components"]["Renderable"]["asset"].as_str() {
        links.insert(Asset(id.into()));
    }
    for child in doc["children"].as_array().into_iter().flatten() {
        prefab_refs(child, links)
    }
}

/// Qualified IDs, actual inherited properties and bindings on each revision.
/// Resolving again after each isolated edit catches newly bound assets too.
#[derive(Default)]
pub(super) struct Graph(BTreeMap<Key, Row>);
impl Graph {
    pub(super) fn load(root: &Path) -> Result<Self> {
        let mut rows = BTreeMap::new();
        for id in super::documents(root, "prefabs", ".prefab.json")? {
            let bytes =
                ronin_project::read_local(root, &format!("prefabs/{id}.prefab.json"), 8 << 20)?;
            let mut row = Row::default();
            prefab_refs(&serde_json::from_slice(&bytes)?, &mut row.links);
            rows.insert(Prefab(id), row);
        }
        for scene in super::documents(root, "scenes", ".scene.json")? {
            let resolved = ronin_scene::load(root, &scene)?;
            ensure!(
                rows.len() + resolved.world.len() <= 100_000,
                "E_LIMIT: reconcile entity budget"
            );
            for id in resolved.world.query("Transform")? {
                let entity = resolved.world.entity(&id)?;
                let mut row = Row::default();
                let mut fields = entity.components.clone();
                fields.insert("Transform".into(), json!(entity.transform));
                fields.insert("Parent".into(), json!({"entity":entity.parent}));
                for (component, values) in fields {
                    let refs = &ronin_world::registry()[&component]["references"];
                    for (field, value) in values.as_object().context("E_COMPONENT")? {
                        row.fields
                            .insert(format!("{component}.{field}"), value.clone());
                        if let Some(id) = value.as_str() {
                            match refs[field].as_str() {
                                Some("asset") => {
                                    row.links.insert(Asset(id.into()));
                                }
                                Some("entity") => {
                                    row.links.insert(Entity(scene.clone(), id.into()));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                for component in resolved.origins[&id.0]
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.values())
                {
                    for source in component
                        .as_object()
                        .into_iter()
                        .flat_map(|m| m.values())
                        .filter_map(Value::as_str)
                    {
                        if let Some(("prefab" | "variant", name)) = source.split_once(':') {
                            row.links.insert(Prefab(name.into()));
                        }
                    }
                }
                if let Some((parent, _)) = id.0.rsplit_once('/') {
                    row.links.insert(Entity(scene.clone(), parent.into()));
                }
                rows.insert(Entity(scene.clone(), id.0), row);
            }
        }
        Ok(Self(rows))
    }
}

#[derive(Default)]
pub(super) struct Impact {
    writes: BTreeMap<Key, Fields>,
    reads: BTreeMap<Key, Key>,
}

impl Impact {
    pub(super) fn derive(batch: &Batch, before: &Graph, after: &Graph) -> Result<Self> {
        let mut impact = Self::default();
        for op in &batch.operations {
            impact.operation(op)?;
            if let Operation::Scene(SceneOp::EntityDuplicate {
                scene,
                entity_id,
                new_id,
            }) = op
            {
                let prefix = format!("{entity_id}/");
                for key in before.0.keys() {
                    if matches!(key,Entity(s,id) if s==scene && id.starts_with(&prefix)) {
                        impact
                            .reads
                            .insert(key.clone(), Entity(scene.clone(), new_id.clone()));
                    }
                }
            }
        }
        // Include effective changes inherited by prefab variants and every
        // created/deleted child. Explicit writes also reserve local overrides
        // whose resulting value happens to equal the inherited default.
        for (key, old) in &before.0 {
            if !matches!(key, Entity(..)) {
                continue;
            }
            let Some(new) = after.0.get(key) else {
                impact.whole(key.clone(), Value::Null);
                continue;
            };
            if old.fields == new.fields {
                continue;
            }
            let touched = impact.writes.entry(key.clone()).or_default();
            for field in old.fields.keys().chain(new.fields.keys()) {
                if old.fields.get(field) != new.fields.get(field) {
                    touched
                        .entry(field.clone())
                        .or_insert_with(|| new.fields.get(field).cloned().unwrap_or(Value::Null));
                }
            }
        }
        for key in after.0.keys().filter(|k| !before.0.contains_key(k)) {
            impact
                .writes
                .entry(key.clone())
                .or_insert_with(|| BTreeMap::from([("*".into(), json!("create"))]));
        }
        // Bound work by traversing each reachable key only once, even in a
        // diamond of references. Keep the initial operation as provenance.
        let mut pending = impact
            .writes
            .keys()
            .map(|k| (k.clone(), k.clone()))
            .chain(impact.reads.iter().map(|(k, v)| (k.clone(), v.clone())))
            .collect::<Vec<_>>();
        let mut visited = BTreeSet::new();
        while let Some((key, via)) = pending.pop() {
            if !visited.insert(key.clone()) {
                continue;
            }
            for graph in [before, after] {
                if let Some(row) = graph.0.get(&key) {
                    for dep in &row.links {
                        if !impact.writes.contains_key(dep) {
                            impact
                                .reads
                                .entry(dep.clone())
                                .or_insert_with(|| via.clone());
                        }
                        pending.push((dep.clone(), via.clone()));
                    }
                }
            }
            ensure!(pending.len() <= 250_000, "E_LIMIT: reconcile dependencies");
        }
        Ok(impact)
    }

    fn whole(&mut self, key: Key, value: Value) {
        self.writes
            .entry(key)
            .or_default()
            .insert("*".into(), value);
    }

    fn patch(&mut self, key: Key, component: &str, value: &Value) -> Result<()> {
        let values = value.as_object().context("E_COMPONENT: expected object")?;
        let touched = self.writes.entry(key).or_default();
        if values.is_empty() {
            touched.insert(component.into(), value.clone());
        }
        for (field, value) in values {
            touched.insert(format!("{component}.{field}"), value.clone());
        }
        Ok(())
    }

    fn operation(&mut self, op: &Operation) -> Result<()> {
        match op {
            Operation::Forge(f) => {
                let key = Asset(f.asset_id().into());
                // The revision covers the entire recipe graph and every baked
                // product. Never infer independence from distinct node names.
                let value = match f {
                    Forge::SetParameter { value, .. } => json!(value),
                    Forge::Apply { operations, .. } if operations.len() == 1 => {
                        let op = &operations[0];
                        op.get("value")
                            .or_else(|| op.get("color"))
                            .unwrap_or(op)
                            .clone()
                    }
                    Forge::Apply { operations, .. } => json!(operations),
                    Forge::Create { recipe, .. } => json!({"create":ronin_core::digest(recipe)?}),
                    Forge::Fork { asset_id, .. } => {
                        self.reads.insert(Asset(asset_id.clone()), key.clone());
                        json!({"fork":asset_id})
                    }
                };
                self.whole(key, value);
            }
            Operation::Bind(crate::Bind::Rebuild { asset_id, .. }) => {
                ensure!(
                    self.writes.contains_key(&Asset(asset_id.clone())),
                    "E_BIND: unpaired rebuild"
                );
            }
            Operation::Scene(op) => match op {
                SceneOp::SceneCreate { scene } => {
                    self.whole(Scene(scene.scene_id.clone()), json!("create"))
                }
                SceneOp::EntityCreate { scene, entity } => {
                    self.whole(Entity(scene.clone(), entity.id.clone()), json!("create"))
                }
                SceneOp::EntityDelete { scene, entity_id } => {
                    self.whole(Entity(scene.clone(), entity_id.clone()), Value::Null)
                }
                SceneOp::EntityDuplicate {
                    scene,
                    entity_id,
                    new_id,
                } => {
                    let key = Entity(scene.clone(), new_id.clone());
                    self.reads
                        .insert(Entity(scene.clone(), entity_id.clone()), key.clone());
                    self.whole(key, json!({"duplicate":entity_id}));
                }
                SceneOp::EntityReparent {
                    scene,
                    entity_id,
                    parent,
                } => self.whole(
                    Entity(scene.clone(), entity_id.clone()),
                    json!({"parent":parent}),
                ),
                SceneOp::ComponentSet {
                    scene,
                    entity_id,
                    component,
                    value,
                } => self.patch(Entity(scene.clone(), entity_id.clone()), component, value)?,
                SceneOp::ComponentRemove {
                    scene,
                    entity_id,
                    component,
                } => {
                    self.writes
                        .entry(Entity(scene.clone(), entity_id.clone()))
                        .or_default()
                        .insert(component.clone(), Value::Null);
                }
                SceneOp::PrefabCreate { prefab } => {
                    self.whole(Prefab(prefab.prefab_id.clone()), json!("create"))
                }
                SceneOp::PrefabSet {
                    prefab_id,
                    component,
                    value,
                } => self.patch(Prefab(prefab_id.clone()), component, value)?,
                SceneOp::AssetBind {
                    scene,
                    entity_id,
                    asset_id,
                } => self.patch(
                    Entity(scene.clone(), entity_id.clone()),
                    "Renderable",
                    &json!({"asset":asset_id}),
                )?,
            },
        }
        Ok(())
    }

    fn details(&self, key: &Key) -> Value {
        let Some(values) = self.writes.get(key) else {
            return Value::Null;
        };
        if values.len() == 1 {
            values.values().next().unwrap().clone()
        } else {
            json!(values)
        }
    }

    pub(super) fn conflicts(&self, other: &Self) -> Vec<Value> {
        let mut rows = vec![];
        for (key, left) in &self.writes {
            if let Some(right) = other.writes.get(key) {
                for (field, x) in left {
                    let item = right.iter().find(|(other, _)| {
                        let other = other.as_str();
                        field == "*"
                            || other == "*"
                            || field == other
                            || field.split_once('.').is_some_and(|(c, _)| c == other)
                            || other.split_once('.').is_some_and(|(c, _)| c == field)
                    });
                    if let Some((right_field, y)) = item {
                        let mut row = key.description();
                        row["reason"] = json!("overlapping_writes");
                        row["field"] = json!(field);
                        row["right_field"] = json!(right_field);
                        row["left"] = x.clone();
                        row["right"] = y.clone();
                        rows.push(row);
                        if rows.len() == 32 {
                            return rows;
                        }
                        break;
                    }
                }
            }
        }
        for (writer, reader, side, read_side) in [
            (self, other, "left", "right"),
            (other, self, "right", "left"),
        ] {
            for key in writer.writes.keys() {
                if let Some(via) = reader.reads.get(key) {
                    let mut row = key.description();
                    row["reason"] = json!("dependency");
                    row["via"] = via.description();
                    row[side] = writer.details(key);
                    row[read_side] = reader.details(via);
                    rows.push(row);
                    if rows.len() == 32 {
                        return rows;
                    }
                }
            }
        }
        rows
    }
}
