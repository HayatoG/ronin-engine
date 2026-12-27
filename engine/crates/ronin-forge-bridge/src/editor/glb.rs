//! Existing GLBs stay original authoring sources. Edit those bytes through
//! Forge's strict path, never the generated runtime representation.
use super::{Native, batch, forge, publish};
use anyhow::{Context, Result, ensure};
use forge::{
    SourceAsset,
    character::{RegionEdit, VertexEdit},
    edit::Operation,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", deny_unknown_fields)]
pub(super) enum Region {
    #[serde(rename = "character.edit_region")]
    Edit {
        expected_hash: Option<String>,
        accessor: usize,
        positions: Vec<VertexEdit>,
        #[serde(default)]
        recompute_normals: bool,
    },
}

pub(super) fn inspect(bytes: Vec<u8>) -> Result<Value> {
    let source = SourceAsset::parse(bytes)?;
    let mut report = source.inspect()?;
    let doc = source.json();
    let mut operations = vec![];
    let mut regions = vec![];
    let mut nodes = report["nodes"].take();
    let list = nodes.as_array_mut().context("E_CONTRACT: GLB nodes")?;
    if list.iter().any(|n| n["eligible"] == true) {
        operations.push("node.scale_local");
    }
    for (i, node) in list.iter_mut().enumerate() {
        node["scale"] = doc["nodes"][i]
            .get("scale")
            .cloned()
            .unwrap_or_else(|| json!([1, 1, 1]));
        if node["skin"].is_null()
            || report["opaque_extensions"] == true
            || report["opaque_chunks"] == true
        {
            continue;
        }
        let Some(mesh) = node["mesh"].as_u64().map(|v| v as usize) else {
            continue;
        };
        if !report["reverse"]["meshes"][mesh]
            .as_array()
            .is_some_and(|v| v.len() == 1)
        {
            continue;
        }
        for primitive in doc["meshes"][mesh]["primitives"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let attrs = &primitive["attributes"];
            if attrs.get("TANGENT").is_some()
                || primitive["targets"].as_array().is_some_and(|targets| {
                    targets
                        .iter()
                        .any(|t| t.get("NORMAL").is_some() || t.get("TANGENT").is_some())
                })
            {
                continue;
            }
            let pos = attrs["POSITION"].as_u64().context("E_ACCESSOR: POSITION")? as usize;
            if report["reverse"]["accessors"][pos]
                .as_array()
                .is_some_and(|v| v.len() == 1)
            {
                regions.push(
                    json!({"node":node["id"],"accessor":pos,"count":doc["accessors"][pos]["count"],
                    "requires_recompute_normals":attrs.get("NORMAL").is_some()}),
                );
            }
        }
    }
    if !regions.is_empty() {
        operations.push("character.edit_region");
    }
    report["nodes"] = nodes;
    report["operations"] = json!(operations);
    report["regions"] = json!(regions);
    report["parameters"] = json!({});
    report["kind"] = json!("glb");
    Ok(report)
}

fn scale(root: &Path, bytes: Vec<u8>, ops: Vec<Operation>) -> Result<Vec<u8>> {
    if ops.is_empty() {
        return Ok(bytes);
    }
    let scratch = tempfile::tempdir_in(root)?;
    let input = scratch.path().join("original.glb");
    let project = scratch.path().join("edit.forge.json");
    let output = scratch.path().join("candidate.glb");
    publish(&input, &bytes, false)?;
    let imported = forge::import(&input, &project)?;
    let revision = imported["revision"]
        .as_str()
        .context("E_CONTRACT: import revision")?;
    forge::agent_edit(&project, batch(revision, ops), true)?;
    forge::export(&project, "strict", &output)?;
    forge::read_limited(&output)
}

pub(super) fn edit(root: &Path, mut bytes: Vec<u8>, edits: Vec<Native>) -> Result<Vec<u8>> {
    let first_hash = forge::hash(&bytes);
    let mut current = first_hash.clone();
    let mut pending = vec![];
    for edit in edits {
        match edit {
            Native::Recipe(_) => anyhow::bail!("E_CONTRACT: a GLB requires a native GLB operation"),
            Native::Node(mut op) => {
                // A regional edit preserves node indices but the next private
                // import will derive its IDs from the new intermediate hash.
                let Operation::ScaleLocal { target, .. } = &mut op;
                if first_hash != current
                    && let Some(index) = target.strip_prefix(&format!("node_{first_hash}_"))
                    && index.parse::<usize>().is_ok()
                {
                    *target = format!("node_{current}_{index}");
                }
                pending.push(op);
            }
            Native::Region(Region::Edit {
                expected_hash,
                accessor,
                positions,
                recompute_normals,
            }) => {
                if let Some(hash) = expected_hash {
                    ensure!(
                        hash == first_hash,
                        "E_REVISION_CONFLICT: regional source hash"
                    );
                }
                bytes = scale(root, bytes, std::mem::take(&mut pending))?;
                let source = SourceAsset::parse(bytes)?;
                let edit = RegionEdit {
                    expected_hash: source.hash().into(),
                    accessor,
                    positions,
                    recompute_normals,
                };
                (bytes, _) = forge::character::edit_region(&source, &edit)?;
                current = forge::hash(&bytes);
            }
        }
    }
    scale(root, bytes, pending)
}
