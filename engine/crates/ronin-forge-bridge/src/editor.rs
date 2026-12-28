//! Per-asset edits inside the project transaction's private directory. The
//! caller owns the scene bindings, undo history and final project publication.
//! No child processes, CLI invocations or changes to a live game are involved.
mod catalog;
mod glb;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, ensure};
use catalog::{Catalog, Entry};
use ronin_asset::AssetBundle;
use ronin_forge::{
    self as forge,
    bake::{self, BakeProfile},
    model::{Builder, Recipe},
    storage::publish,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Operation {
    #[serde(rename = "forge.set_parameter")]
    SetParameter {
        asset_id: String,
        expected_asset_revision: String,
        parameter: String,
        value: f32,
    },
    #[serde(rename = "forge.apply")]
    Apply {
        asset_id: String,
        expected_asset_revision: String,
        #[schemars(with = "Vec<Native>", length(min = 1, max = 256))]
        operations: Vec<Value>,
    },
    #[serde(rename = "forge.create")]
    Create {
        asset_id: String,
        /// Declaration supplied by the asset author. No rights are inferred.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = 512))]
        license: Option<String>,
        #[schemars(with = "Recipe")]
        recipe: Value,
    },
    #[serde(rename = "asset.fork")]
    Fork {
        asset_id: String,
        expected_asset_revision: String,
        new_id: String,
    },
}

impl Operation {
    /// The destination ID, which differs from the source ID for a local fork.
    pub fn asset_id(&self) -> &str {
        match self {
            Self::SetParameter { asset_id, .. }
            | Self::Apply { asset_id, .. }
            | Self::Create { asset_id, .. } => asset_id,
            Self::Fork { new_id, .. } => new_id,
        }
    }
}

// The same operation types used by the Forge CLI define the nested schema.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum Native {
    Recipe(Box<forge::recipe_edit::RecipeOperation>),
    Node(forge::edit::Operation),
    Region(glb::Region),
}

struct Source {
    bytes: Vec<u8>,
    bundle: AssetBundle,
    revision: String,
}

impl Source {
    fn prepare(entry: &Entry, bytes: Vec<u8>) -> Result<Self> {
        let input = if entry.recipe() {
            let recipe = serde_json::from_value(ronin_gltf::parse_json(&bytes)?)
                .context("E_CONTRACT: invalid recipe")?;
            Builder::default().build(&recipe)?
        } else {
            ronin_asset_io::decode(&bytes)?
        };
        // An imported GLB can carry a producer's revision in extras. Strict
        // edits preserve those extras, so compare the actual source digest.
        let revision = if entry.recipe() {
            input.revision.clone()
        } else {
            forge::hash(&bytes)
        };
        let (bundle, _) = bake::prepare(input, &BakeProfile::named(&entry.profile)?)?;
        Ok(Self {
            bytes,
            bundle,
            revision,
        })
    }

    fn edit(self, root: &Path, entry: &Entry, operations: &[Value]) -> Result<Vec<u8>> {
        ensure!(!operations.is_empty(), "E_CONTRACT: empty Forge batch");
        ensure!(operations.len() <= 256, "E_LIMIT: Forge batch");
        let edits = operations
            .iter()
            .map(|op| {
                Native::deserialize(op).context("E_CONTRACT: unknown or malformed Forge operation")
            })
            .collect::<Result<Vec<_>>>()?;
        if !entry.recipe() {
            return glb::edit(root, self.bytes, edits);
        }
        let edits = edits
            .into_iter()
            .map(|edit| {
                let Native::Recipe(op) = edit else {
                    anyhow::bail!("E_CONTRACT: expected a recipe operation")
                };
                Ok(op)
            })
            .collect::<Result<Vec<_>>>()?;
        // The native transaction writes checkpoint and lock files. Isolate
        // these in a disposable subdirectory even within the private stage.
        let scratch = tempfile::tempdir_in(root)?;
        let path = scratch.path().join("edit.forge.json");
        publish(&path, &self.bytes, false)?;
        forge::agent_edit(&path, batch(&self.revision, edits), true)?;
        forge::read_limited(&path)
    }
}

fn batch(revision: &str, operations: impl Serialize) -> Value {
    json!({"schema_version":1, "expected_revision":revision, "policy":"strict", "operations":operations})
}

/// Describe the current source, native Forge targets and the sealed runtime
/// pair. The complete recipe is available for creating a distinct asset.
pub fn inspect(root: &Path, id: &str) -> Result<Value> {
    let catalog = Catalog::open(root)?;
    let (entry, source) = catalog.load(root, id, None)?;
    let mut info = if entry.recipe() {
        let raw = ronin_gltf::parse_json(&source.bytes)?;
        let recipe: Recipe = serde_json::from_value(raw.clone())?;
        let mut report = forge::model::inspect_recipe(&recipe)?;
        let mut available = vec![
            "recipe.set_material",
            "recipe.append_modifier",
            "recipe.set_clip",
        ];
        if !recipe.parameters.is_empty() {
            available.push("recipe.set_parameter");
            report["parameters"] = raw["parameters"].clone();
        }
        report["kind"] = json!("recipe");
        report["operations"] = json!(available);
        report["modifiers"] = json!([
            "extrude_faces",
            "inset",
            "bevel_edges",
            "cut",
            "assign_material",
            "project_uv"
        ]);
        report["recipe"] = raw;
        report
    } else {
        glb::inspect(source.bytes)?
    };
    info["asset_id"] = json!(id);
    info["source"] = json!(entry.source);
    info["source_hash"] = json!(entry.source_hash);
    info["asset_revision"] = json!(source.revision);
    info["runtime_revision"] = json!(source.bundle.revision);
    info["profile"] = json!(entry.profile);
    info["license"] = json!(entry.license);
    info["collider_count"] = json!(source.bundle.colliders.len());
    Ok(info)
}

/// Mutate only a private, exclusive staging tree. A caller must discard the
/// whole tree on any error, including I/O failures during the last writes.
pub fn apply(root: &Path, op: &Operation) -> Result<Value> {
    let mut catalog = Catalog::open(root)?;
    let destination = op.asset_id();
    let create = matches!(op, Operation::Create { .. } | Operation::Fork { .. });
    let (mut entry, bytes) = match op {
        Operation::Create {
            recipe, license, ..
        } => {
            let mut entry = catalog.new_entry(root, destination, None)?;
            if let Some(value) = license {
                ensure!(
                    !value.trim().is_empty()
                        && value.len() <= 512
                        && !value.chars().any(char::is_control),
                    "E_LICENSE: {destination}"
                );
                entry.license.clone_from(value);
            }
            let scratch = tempfile::tempdir_in(root)?;
            let candidate = scratch.path().join("new.forge.json");
            forge::create_recipe(recipe.clone(), &candidate)?;
            (entry, forge::read_limited(&candidate)?)
        }
        Operation::Fork {
            asset_id,
            expected_asset_revision,
            ..
        } => {
            let (base, source) = catalog.load(root, asset_id, Some(expected_asset_revision))?;
            let entry = catalog.new_entry(root, destination, Some(base))?;
            (entry, source.bytes)
        }
        Operation::SetParameter {
            expected_asset_revision,
            parameter,
            value,
            ..
        } => {
            let (entry, source) = catalog.load(root, destination, Some(expected_asset_revision))?;
            ensure!(value.is_finite(), "E_PARAMETER: finite value required");
            let edit = json!({"op":"recipe.set_parameter", "parameter":parameter, "value":value});
            (entry.clone(), source.edit(root, entry, &[edit])?)
        }
        Operation::Apply {
            expected_asset_revision,
            operations,
            ..
        } => {
            let (entry, source) = catalog.load(root, destination, Some(expected_asset_revision))?;
            (entry.clone(), source.edit(root, entry, operations)?)
        }
    };

    let source = Source::prepare(&entry, bytes)?;
    let glb = ronin_gltf::encode(&source.bundle)?;
    let manifest = ronin_asset_io::encode_manifest(&source.bundle, &entry.profile, &glb)?;
    let decoded = ronin_asset_io::load(&glb, &manifest)?;
    ensure!(
        crate::same_content(&source.bundle, &decoded),
        "E_PRESERVATION: runtime round trip"
    );
    entry.source_hash = forge::hash(&source.bytes);
    let report = json!({
        "asset_id":destination, "asset_revision":source.revision, "runtime_revision":source.bundle.revision,
        "source_hash":entry.source_hash, "glb_hash":forge::hash(&glb), "manifest_hash":forge::hash(&manifest),
        "profile":entry.profile,"source":entry.source,"glb":entry.glb,"manifest":entry.manifest,
        "collider_count":source.bundle.colliders.len(),"nodes":source.bundle.nodes.len()
    });
    catalog.store(root, entry, create, [&source.bytes, &glb, &manifest])?;
    Ok(report)
}
