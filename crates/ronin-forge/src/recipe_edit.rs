//! Optimistic recipe edits. The only mutable publication point is the
//! .forge.json file, after validating the complete candidate and its GLB.
use crate::{
    model::{Builder, Recipe},
    read_limited, storage,
};
use anyhow::{Context, Result, ensure};
use ronin_asset::{AssetBundle, pbr::Surface};
use ronin_document::recipe::Modifier;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs::File, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecipeBatch {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    #[schemars(length(min = 1))]
    pub expected_revision: String,
    #[schemars(regex(pattern = "^strict$"))]
    pub policy: String,
    #[schemars(length(min = 1, max = 256))]
    pub operations: Vec<RecipeOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum RecipeOperation {
    #[serde(rename = "recipe.set_clip")]
    SetClip {
        id: String,
        channels: Vec<ronin_document::recipe::Channel>,
    },
    #[serde(rename = "recipe.set_parameter")]
    SetParameter { parameter: String, value: f32 },
    #[serde(rename = "recipe.append_modifier")]
    AppendModifier { target: String, modifier: Modifier },
    #[serde(rename = "recipe.set_material")]
    SetMaterial {
        material: String,
        color: [f32; 4],
        surface: Option<Box<Surface>>,
    },
}

impl RecipeBatch {
    /// Prepare an independent revision. The caller must validate the geometry
    /// and all material bindings via Builder before committing it.
    fn prepare(self, original: &Recipe) -> Result<Recipe> {
        ensure!(
            self.schema_version == 1 && self.policy == "strict",
            "E_CONTRACT: expected v1 strict recipe batch"
        );
        ensure!(
            !self.operations.is_empty(),
            "E_CONTRACT: empty operation list"
        );
        ensure!(
            self.operations.len() <= 256,
            "E_LIMIT: at most 256 operations"
        );
        ensure!(
            original.revision()? == self.expected_revision,
            "E_REVISION_CONFLICT: refresh inspection and replan"
        );
        let mut candidate = original.clone();
        candidate.generation = candidate
            .generation
            .checked_add(1)
            .context("E_LIMIT: generation overflow")?;
        for op in self.operations {
            match op {
                RecipeOperation::SetClip { id, channels } => {
                    ensure!(
                        !id.trim().is_empty() && !channels.is_empty(),
                        "E_CONTRACT: empty clip"
                    );
                    candidate.clips.insert(id, channels);
                }
                RecipeOperation::SetParameter { parameter, value } => {
                    ensure!(value.is_finite(), "E_PARAMETER: expected finite value");
                    *candidate
                        .parameters
                        .get_mut(&parameter)
                        .with_context(|| format!("E_PARAMETER: unknown {parameter}"))? = value;
                }
                RecipeOperation::AppendModifier { target, modifier } => {
                    // Builder validates the resolved target, including #N instances.
                    let steps = candidate.modifiers.entry(target).or_default();
                    ensure!(steps.len() < 256, "E_LIMIT: modifier count");
                    steps.push(modifier);
                }
                RecipeOperation::SetMaterial {
                    material,
                    color,
                    surface,
                } => {
                    ensure!(
                        candidate.materials.contains_key(&material) || material == "default",
                        "E_MATERIAL: unknown {material}"
                    );
                    ensure!(
                        color.iter().all(|v| (0.0..=1.0).contains(v)),
                        "E_MATERIAL: expected linear RGBA"
                    );
                    candidate.materials.insert(material.clone(), color);
                    if let Some(surface) = surface {
                        surface.validate()?;
                        candidate.surfaces.insert(material, *surface);
                    }
                }
            }
        }
        Ok(candidate)
    }
}

fn check_path(path: &Path) -> Result<()> {
    ensure!(
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".forge.json")),
        "E_CONTRACT: recipe must end in .forge.json"
    );
    ensure!(!path.is_symlink(), "E_PERMISSION: symbolic link project");
    Ok(())
}

fn parse(input: Value) -> Result<Recipe> {
    serde_json::from_value(input).context("E_CONTRACT: invalid procedural recipe")
}

fn checked_bytes(recipe: &Recipe, bundle: &AssetBundle) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec_pretty(recipe)?;
    let restored = parse(ronin_gltf::parse_json(&bytes)?)?;
    ensure!(
        restored.revision()? == bundle.revision,
        "E_PRESERVATION: unstable recipe revision"
    );
    ronin_gltf::encode(bundle)?;
    Ok(bytes)
}

fn lock(dir: &Path) -> Result<File> {
    let path = dir.join("write.lock");
    // The storage primitive checks ancestor links, creates missing physical
    // directories and never replaces the lock file, even in a creation race.
    if let Err(error) = storage::publish(&path, &[], false)
        && !error.to_string().starts_with("E_DESTINATION_EXISTS:")
    {
        return Err(error);
    }
    ensure!(!path.is_symlink(), "E_PERMISSION: lock path");
    let file = File::options()
        .read(true)
        .write(true)
        .open(path)
        .context("E_IO: recipe lock")?;
    crate::write_lock(&file)?;
    Ok(file)
}

fn checkpoint(dir: &Path, original: &[u8]) -> Result<()> {
    let versions = dir.join("revisions");
    ensure!(!versions.is_symlink(), "E_PERMISSION: revision storage");
    let file = versions.join(format!("{}.recipe.json", crate::hash(original)));
    ensure!(!file.is_symlink(), "E_PERMISSION: revision checkpoint");
    if file.try_exists()? {
        ensure!(
            read_limited(&file)? == original,
            "E_REVISION_CONFLICT: corrupt recipe checkpoint"
        );
        return Ok(());
    }
    if versions.try_exists()? {
        let used = std::fs::read_dir(&versions)?.try_fold(0u64, |bytes, entry| -> Result<_> {
            Ok(bytes.saturating_add(entry?.metadata()?.len()))
        })?;
        ensure!(
            used.saturating_add(original.len() as u64) <= ronin_gltf::MAX_BYTES as u64,
            "E_LIMIT: revision quota"
        );
    }
    storage::publish(&file, original, false)
}

// Compare resolved primitives, not internal table offsets. Adding an
// instance-local modifier can renumber untouched meshes and materials.
fn same_geometry(a: &AssetBundle, i: usize, b: &AssetBundle, j: usize) -> bool {
    let left = &a.meshes[i].primitives;
    let right = &b.meshes[j].primitives;
    left.len() == right.len()
        && left.iter().zip(right).all(|(p, q)| {
            p.positions == q.positions
                && p.normals == q.normals
                && p.uvs == q.uvs
                && p.extra_uvs == q.extra_uvs
                && p.tangents == q.tangents
                && p.indices == q.indices
                && p.material.map(|id| &a.materials[id]) == q.material.map(|id| &b.materials[id])
        })
}

fn changes(before: &AssetBundle, after: &AssetBundle) -> Result<Vec<String>> {
    let mut changed = Vec::new();
    let mut moved = Vec::new();
    let mut shared = BTreeMap::new();
    ensure!(
        before.nodes.len() == after.nodes.len(),
        "E_PRESERVATION: part count changed"
    );
    for (old, new) in before.nodes.iter().zip(&after.nodes) {
        ensure!(
            old.id == new.id && old.parent == new.parent,
            "E_PRESERVATION: part identity changed"
        );
        let parent_moved = match new.parent {
            Some(i) => *moved
                .get(i)
                .context("E_REFERENCE: expected parent before child")?,
            None => false,
        };
        let motion = parent_moved
            || old.translation != new.translation
            || old.rotation != new.rotation
            || old.scale != new.scale;
        moved.push(motion);
        let geometry = match (old.mesh, new.mesh) {
            (None, None) => false,
            (Some(i), Some(j)) => *shared
                .entry((i, j))
                .or_insert_with(|| !same_geometry(before, i, after, j)),
            _ => true,
        };
        if motion || geometry {
            changed.push(new.id.clone());
        }
    }
    if before.clips != after.clips {
        for clip in &after.clips {
            if !before.clips.contains(clip) {
                changed.push(format!("clip/{}", clip.id));
            }
        }
    }
    Ok(changed)
}

fn report(
    builder: &Builder,
    bundle: &AssetBundle,
    previous: Option<&str>,
    changed: Vec<String>,
    published: bool,
    path: &Path,
) -> Result<Value> {
    let n = changed.len();
    let mut count = 0;
    let mut bytes = 0;
    for id in &changed {
        bytes += serde_json::to_vec(id)?.len() + 1;
        if bytes > 48 * 1024 {
            break;
        }
        count += 1;
    }
    let revision = if published {
        &bundle.revision
    } else {
        previous.context("E_INTERNAL: missing prior revision")?
    };
    Ok(
        json!({"schema_version":1,"ok":true,"published":published,"revision_before":previous,
        "revision":revision,"proposed_revision":bundle.revision,"changed":&changed[..count],
        "changed_count":n,"changed_truncated":count<n,"artifacts":published.then_some(path).into_iter().collect::<Vec<_>>(),
        "preserved":["part IDs","parent links"],"losses":[],"diagnostics":[],"unverified":["Khronos"],
        "metrics":{"geometry_hits":builder.hits,"geometry_misses":builder.misses,
            "packed_reused":builder.packed_reused,"packed_rebuilt":builder.packed_rebuilt}}),
    )
}

/// Create an exclusive new project from a declarative recipe.
pub fn create_recipe(recipe: Value, out: &Path) -> Result<Value> {
    check_path(out)?;
    let recipe = parse(recipe)?;
    ensure!(
        recipe.generation == 0,
        "E_CONTRACT: new recipe must start at generation zero"
    );
    let mut builder = Builder::default();
    let bundle = builder.build(&recipe)?;
    let bytes = checked_bytes(&recipe, &bundle)?;
    let ids = bundle.nodes.iter().map(|n| n.id.clone()).collect();
    let result = report(&builder, &bundle, None, ids, true, out)?;
    storage::publish(out, &bytes, false)?;
    Ok(result)
}

/// A plan uses only memory. Apply re-reads and rebuilds under a stable lock.
pub fn edit_recipe(project: &Path, batch: Value, apply: bool) -> Result<Value> {
    check_path(project)?;
    let batch: RecipeBatch =
        serde_json::from_value(batch).context("E_CONTRACT: invalid recipe batch")?;
    let dir = project
        .parent()
        .context("E_IO: project parent")?
        .join(".forge");
    let _guard = apply.then(|| lock(&dir)).transpose()?;
    let bytes = read_limited(project)?;
    let original = parse(ronin_gltf::parse_json(&bytes)?)?;
    let candidate = batch.prepare(&original)?;
    let mut builder = Builder::default();
    let before = builder.build(&original)?;
    let after = builder.build(&candidate)?;
    let staged = checked_bytes(&candidate, &after)?;
    let changed = changes(&before, &after)?;
    let result = report(
        &builder,
        &after,
        Some(&before.revision),
        changed,
        apply,
        project,
    )?;
    if apply {
        checkpoint(&dir, &bytes)?;
        ensure!(
            read_limited(project)? == bytes,
            "E_REVISION_CONFLICT: recipe changed during preparation"
        );
        storage::publish(project, &staged, true)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    const CHEST: &str = include_str!("../../../examples/chest/chest.forge.json");

    fn batch(revision: &Value, operations: Value) -> Value {
        json!({"schema_version":1,"expected_revision":revision,"policy":"strict","operations":operations})
    }
    fn lid(revision: &Value, thickness: f32) -> Value {
        batch(
            revision,
            json!([{"op":"recipe.set_parameter","parameter":"lid_thickness_m","value":thickness}]),
        )
    }

    #[test]
    fn plan_is_read_only_and_restoring_an_old_value_does_not_restore_its_revision() -> Result<()> {
        let tmp = tempdir()?;
        let file = tmp.path().join("baú.forge.json");
        let input = serde_json::from_str(CHEST)?;
        let imported = create_recipe(input, &file)?;
        let first = read_limited(&file)?;
        let initial = ronin_gltf::parse_json(&first)?;
        assert!(initial.get("generation").is_none());
        let mut explicit = initial;
        explicit["generation"] = json!(0);
        assert_eq!(parse(explicit)?.revision()?, imported["revision"]);
        let request = lid(&imported["revision"], 0.14);
        let plan = edit_recipe(&file, request.clone(), false)?;
        assert_eq!(plan["revision"], imported["revision"]);
        assert_eq!(plan["published"], false);
        assert_eq!(read_limited(&file)?, first);
        assert_eq!(std::fs::read_dir(tmp.path())?.count(), 1);
        let changed = plan["changed"].as_array().unwrap();
        let mut ids: Vec<_> = changed.iter().map(|id| id.as_str().unwrap()).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            [
                "lid",
                "lid_band_left",
                "lid_band_right",
                "top_panel",
                "top_strap_left",
                "top_strap_right"
            ]
        );
        let result = edit_recipe(&file, request.clone(), true)?;
        assert_eq!(result["changed"], plan["changed"]);
        assert_eq!(result["revision"], plan["proposed_revision"]);
        assert!(result["metrics"]["geometry_hits"].as_u64().unwrap() > 0);
        assert_eq!(
            read_limited(
                &tmp.path()
                    .join(".forge/revisions")
                    .join(format!("{}.recipe.json", crate::hash(&first)))
            )?,
            first
        );
        let restored = edit_recipe(&file, lid(&result["revision"], 0.1), true)?;
        assert_ne!(restored["revision"], imported["revision"]);
        let current = crate::model::recipe(&file)?;
        assert_eq!(current.generation, 2);
        assert_eq!(current.parameters["lid_thickness_m"], 0.1);
        assert!(
            edit_recipe(&file, request, true)
                .unwrap_err()
                .to_string()
                .starts_with("E_REVISION_CONFLICT")
        );
        Ok(())
    }

    fn twins() -> Value {
        json!({"schema_version":1,"materials":{"wood":[0.1,0.2,0.3,1]},
            "nodes":{"board":{"kind":"box","material":"wood"},"copy":{"instance":"board"},"twin":{"instance":"board"}}})
    }

    #[test]
    fn modifier_is_instance_local_and_material_changes_all_bound_parts() -> Result<()> {
        let tmp = tempdir()?;
        let path = tmp.path().join("boards.forge.json");
        let created = create_recipe(twins(), &path)?;
        let op = json!({"op":"recipe.append_modifier","target":"copy","modifier":{
            "op":"inset","selection":{"by":"faces","indices":[1]},"expected":1,"distance":0.1}});
        let edit = edit_recipe(&path, batch(&created["revision"], json!([op])), true)?;
        assert_eq!(edit["changed"], json!(["copy"]));
        let op = json!({"op":"recipe.set_material","material":"wood","color":[0.1,0.5,0.9,1],"surface":{"emissive":[0.1,0.1,0.1]}});
        let recolor = edit_recipe(&path, batch(&edit["revision"], json!([op])), true)?;
        assert_eq!(recolor["changed"], json!(["board", "copy", "twin"]));
        assert_eq!(
            crate::model::recipe(&path)?.surfaces["wood"].emissive,
            [0.1; 3]
        );
        Ok(())
    }

    #[test]
    fn invalid_second_action_cannot_publish_partial_geometry() -> Result<()> {
        let tmp = tempdir()?;
        let path = tmp.path().join("boards.forge.json");
        let created = create_recipe(twins(), &path)?;
        let before = read_limited(&path)?;
        assert!(create_recipe(twins(), &path).is_err());
        let ops = json!([
            {"op":"recipe.set_material","material":"wood","color":[1,1,1,1]},
            {"op":"recipe.append_modifier","target":"copy","modifier":{
                "op":"inset","selection":{"by":"faces","indices":[1]},"expected":3,"distance":0.1}}
        ]);
        let bad = batch(&created["revision"], ops);
        assert!(
            edit_recipe(&path, bad, true)
                .unwrap_err()
                .to_string()
                .starts_with("E_SELECTION")
        );
        assert_eq!(read_limited(&path)?, before);
        let mut unexpected = batch(
            &created["revision"],
            json!([{"op":"recipe.set_parameter","parameter":"x","value":1}]),
        );
        unexpected["operations"][0]["override"] = json!(true);
        assert!(serde_json::from_value::<RecipeBatch>(unexpected).is_err());
        Ok(())
    }

    #[test]
    fn concurrent_writers_cannot_both_publish() -> Result<()> {
        let tmp = tempdir()?;
        let file = tmp.path().join("race.forge.json");
        let input = json!({"schema_version":1,"parameters":{"lid_thickness_m":0.1},
            "nodes":{"lid":{"kind":"box","size":[1,"lid_thickness_m",1]}}});
        let info = create_recipe(input, &file)?;
        let results = std::thread::scope(|scope| {
            let a = scope.spawn(|| edit_recipe(&file, lid(&info["revision"], 0.15), true));
            let b = scope.spawn(|| edit_recipe(&file, lid(&info["revision"], 0.2), true));
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(results.iter().any(|r| {
            r.as_ref()
                .is_err_and(|e| e.to_string().starts_with("E_REVISION_CONFLICT"))
        }));
        assert_eq!(crate::model::recipe(&file)?.generation, 1);
        Ok(())
    }
}
