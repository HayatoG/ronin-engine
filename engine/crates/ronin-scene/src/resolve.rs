use super::*;
use ronin_world::{Command, Spawn, Transform};
use std::{collections::BTreeSet, fs, io::Read, sync::Arc};

fn valid(id: &str) -> Result<()> {
    ensure!(
        !id.trim().is_empty()
            && id.len() <= 256
            && !matches!(id, "." | "..")
            && !id.contains(['/', '\\', ':'])
            && !id.chars().any(char::is_control),
        "E_ID: invalid scene, prefab or local entity identifier"
    );
    Ok(())
}

// v0 used id, a top-level transform and parent, and rotation instead of
// rotation_xyzw. Refuse ambiguous migrations. Never rewrite a source file.
fn rename(v: &mut Value, old: &str, new: &str) -> Result<()> {
    let obj = v.as_object_mut().context("E_SCENE: expected object")?;
    if let Some(x) = obj.remove(old) {
        ensure!(
            obj.insert(new.into(), x).is_none(),
            "E_MIGRATION: duplicate {new}"
        );
    }
    Ok(())
}
fn migrate_entity(row: &mut Value) -> Result<()> {
    for (field, key) in [("transform", "Transform"), ("parent", "Parent")] {
        if let Some(v) = row
            .as_object_mut()
            .context("E_SCENE: entity")?
            .remove(field)
        {
            if row.get("components").is_none() {
                row["components"] = json!({});
            }
            let map = row["components"]
                .as_object_mut()
                .context("E_SCENE: components")?;
            ensure!(!map.contains_key(key), "E_MIGRATION: duplicate {key}");
            map.insert(
                key.to_owned(),
                if field == "parent" {
                    json!({"entity":v})
                } else {
                    v
                },
            );
        }
    }
    if row["components"].get("Transform").is_some() {
        rename(
            &mut row["components"]["Transform"],
            "rotation",
            "rotation_xyzw",
        )?;
    }
    if let Some(children) = row.get_mut("children").and_then(Value::as_array_mut) {
        for child in children {
            migrate_entity(child)?;
        }
    }
    Ok(())
}

/// Check every prefab, even if no scene instantiates it. Resolve inheritance
/// and children using the normal loader. Final required fields and external
/// entity references depend on the instance and are checked by scene load.
pub fn validate_prefabs(root: &Path) -> Result<Vec<String>> {
    let mut resolver = Resolver::new(root)?;
    let dir = resolver.root.join("prefabs");
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        meta => ensure!(meta?.is_dir(), "E_PATH: invalid prefabs directory"),
    }
    let mut ids = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        if let Some(id) = name
            .to_str()
            .context("E_PATH: non-UTF8 prefab name")?
            .strip_suffix(".prefab.json")
        {
            valid(id)?;
            ids.insert(id.to_owned());
        }
    }
    for id in ids {
        let instance = Entity {
            id: id.clone(),
            prefab: Some(id.clone()),
            ..Default::default()
        };
        resolver.expand(
            id.clone(),
            None,
            vec![(&instance, format!("instance:{id}"))],
            1,
        )?;
        // Discard the staged instance without resolving scene-local references.
        resolver.world = World::default();
        resolver.origins = json!({});
    }
    resolver.migrated.sort();
    Ok(resolver.migrated)
}

pub(super) struct Resolver {
    root: PathBuf,
    migrated: Vec<String>,
    prefabs: BTreeMap<String, Arc<Prefab>>,
    active: Vec<String>,
    world: World,
    origins: Value,
    total: usize,
    bytes_left: u64,
}

impl Resolver {
    pub fn new(root: &Path) -> Result<Self> {
        Ok(Self {
            // The isolated worker already runs in the exact, read-only
            // root. Resolving "." via realpath would open its parents.
            // Descendants still pass ID and no-symlink checks in read().
            root: if root == Path::new(".") {
                root.to_owned()
            } else {
                root.canonicalize()
                    .context("E_PATH: resolving scene root")?
            },
            migrated: vec![],
            prefabs: BTreeMap::new(),
            active: vec![],
            world: World::default(),
            origins: json!({}),
            total: 0,
            bytes_left: 32 << 20,
        })
    }

    fn read(&mut self, kind: &str, name: &str) -> Result<Value> {
        valid(name)?;
        let rel = format!("{kind}s/{name}.{kind}.json");
        let path = self.root.join(&rel);
        ensure!(
            fs::symlink_metadata(path.parent().unwrap())?.is_dir()
                && fs::symlink_metadata(&path)
                    .with_context(|| format!("E_REFERENCE: missing {rel}"))?
                    .is_file(),
            "E_PATH: invalid scene input {rel}"
        );
        let limit = self.bytes_left.min(8 << 20);
        let mut bytes = vec![];
        fs::File::open(&path)?
            .take(limit + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= limit, "E_LIMIT: scene bytes");
        self.bytes_left -= bytes.len() as u64;
        let mut data: Value =
            serde_json::from_slice(&bytes).with_context(|| format!("E_SCENE: {rel}"))?;
        if data["schema_version"] == 0 {
            rename(&mut data, "id", &format!("{kind}_id"))?;
            if kind == "scene" {
                for row in data["entities"]
                    .as_array_mut()
                    .context("E_SCENE: entities")?
                {
                    migrate_entity(row)?;
                }
            } else {
                rename(&mut data, "base", "extends")?;
                migrate_entity(&mut data)?;
            }
            data["schema_version"] = json!(1);
            self.migrated.push(rel.clone());
        }
        ensure!(data["schema_version"] == 1, "E_VERSION: unsupported {rel}");
        ensure!(
            data[format!("{kind}_id")] == name,
            "E_ID: file identity mismatch for {rel}"
        );
        Ok(data)
    }
    pub fn scene(&mut self, name: &str) -> Result<Scene> {
        serde_json::from_value(self.read("scene", name)?).context("E_SCENE: malformed document")
    }

    fn prefab(&mut self, id: &str) -> Result<Arc<Prefab>> {
        if let Some(existing) = self.prefabs.get(id) {
            return Ok(existing.clone());
        }
        let item: Prefab = serde_json::from_value(self.read("prefab", id)?)
            .with_context(|| format!("E_PREFAB: malformed {id}"))?;
        let value = Arc::new(item);
        self.prefabs.insert(id.into(), value.clone());
        Ok(value)
    }

    fn expand(
        &mut self,
        id: String,
        parent: Option<&str>,
        layers: Vec<(&Entity, String)>,
        depth: usize,
    ) -> Result<()> {
        self.total += 1;
        ensure!(
            self.total <= 100_000 && depth <= 64 && id.len() <= 4096,
            "E_LIMIT: expanded scene"
        );
        let mut current = layers.iter().rev().find_map(|(r, _)| r.prefab.clone());
        let checkpoint = self.active.len();
        let mut chain = vec![];
        let mut inheritance = BTreeSet::new();
        if let Some(key) = &current {
            ensure!(!self.active.contains(key), "E_PREFAB_CYCLE: {key}");
            self.active.push(key.clone());
        }
        while let Some(key) = current.take() {
            ensure!(inheritance.insert(key.clone()), "E_PREFAB_CYCLE: {key}");
            ensure!(chain.len() < 64, "E_LIMIT: prefab inheritance");
            let p = self.prefab(&key)?;
            current = p.extends.clone();
            chain.push(p);
        }
        let mut fields = Components::new();
        let mut origins = json!({});
        let mut children: BTreeMap<String, Vec<(&Entity, String)>> = BTreeMap::new();
        apply(
            &mut fields,
            &mut origins,
            "Transform",
            &json!({}),
            "default",
        )?;
        if let Some(parent) = parent {
            apply(
                &mut fields,
                &mut origins,
                "Parent",
                &json!({"entity":parent}),
                &layers[0].1,
            )?;
        }
        let inherited = chain.iter().rev().map(|p| {
            let kind = if p.extends.is_some() {
                "variant"
            } else {
                "prefab"
            };
            (
                &p.components,
                &p.children,
                format!("{kind}:{}", p.prefab_id),
            )
        });
        for (overrides, rows, source) in inherited.chain(
            layers
                .into_iter()
                .map(|(r, s)| (&r.components, &r.children, s)),
        ) {
            for (name, value) in overrides {
                apply(&mut fields, &mut origins, name, value, &source)?;
            }
            let mut names = BTreeSet::new();
            for child in rows {
                valid(&child.id)?;
                ensure!(
                    names.insert(&child.id),
                    "E_ID: duplicate child {}",
                    child.id
                );
                children
                    .entry(child.id.clone())
                    .or_default()
                    .push((child, source.clone()));
            }
        }
        let transform: Transform = serde_json::from_value(fields.remove("Transform").unwrap())
            .with_context(|| format!("E_TRANSFORM: {id}"))?;
        transform.matrix()?;
        let parent = fields
            .remove("Parent")
            .and_then(|v| v["entity"].as_str().map(EntityId::from));
        // A reference to a direct child of this prefab is instance-relative.
        for (name, value) in &mut fields {
            if let Some(refs) = registry()[name]["references"].as_object() {
                for (key, kind) in refs {
                    if kind == "entity"
                        && let Some(raw) = value[key].as_str()
                        && children.contains_key(raw.split('/').next().unwrap())
                    {
                        value[key] = json!(format!("{id}/{raw}"));
                    }
                }
            }
        }
        self.origins[&id] = origins;
        self.world.queue(Command::Spawn(Spawn {
            id: id.clone().into(),
            parent,
            transform,
            components: fields,
        }));
        for (name, layers) in children {
            self.expand(format!("{id}/{name}"), Some(&id), layers, depth + 1)?;
        }
        self.active.truncate(checkpoint);
        Ok(())
    }

    pub fn build(mut self, scene: Scene) -> Result<Resolved> {
        for row in &scene.entities {
            valid(&row.id)?;
            self.expand(
                row.id.clone(),
                None,
                vec![(row, format!("instance:{}", row.id))],
                1,
            )?;
        }
        self.world.flush()?;
        Ok(Resolved {
            world: self.world,
            origins: self.origins,
            scene_id: scene.scene_id.clone(),
            migrated: self.migrated,
            root: self.root,
            scene,
            undo: VecDeque::new(),
        })
    }
}

fn apply(
    components: &mut Components,
    origins: &mut Value,
    name: &str,
    data: &Value,
    source: &str,
) -> Result<()> {
    let defaults = registry()
        .get(name)
        .with_context(|| format!("E_COMPONENT: unknown {name}"))?["defaults"]
        .as_object()
        .unwrap();
    let current = components.entry(name.into()).or_insert_with(|| {
        for key in defaults.keys() {
            origins[name][key] = json!("default");
        }
        Value::Object(defaults.clone())
    });
    for (key, value) in data
        .as_object()
        .with_context(|| format!("E_COMPONENT: expected object {name}"))?
    {
        let default = defaults
            .get(key)
            .with_context(|| format!("E_COMPONENT: unknown {name}.{key}"))?;
        let valid = match default {
            Value::Array(list) => value
                .as_array()
                .is_some_and(|v| v.len() == list.len() && v.iter().all(Value::is_number)),
            Value::Bool(_) => value.is_boolean(),
            Value::Number(_) => value.is_number(),
            Value::Null => value.is_null() || value.as_str().is_some_and(|v| !v.trim().is_empty()),
            Value::String(_) => value.as_str().is_some_and(|v| !v.trim().is_empty()),
            _ => false,
        };
        let spec = &registry()[name];
        let allowed = spec["choices"][key]
            .as_array()
            .is_none_or(|items| items.contains(value));
        let in_range = spec["ranges"][key].as_array().is_none_or(|range| {
            let min = range[0].as_f64().unwrap();
            let max = range[1].as_f64().unwrap();
            let fits = |v: &Value| v.as_f64().is_some_and(|n| (min..=max).contains(&n));
            value
                .as_array()
                .map_or_else(|| fits(value), |items| items.iter().all(fits))
        });
        ensure!(
            valid && allowed && in_range,
            "E_COMPONENT: invalid {name}.{key} in {source}"
        );
        current[key] = value.clone();
        origins[name][key] = json!(source);
    }
    Ok(())
}
