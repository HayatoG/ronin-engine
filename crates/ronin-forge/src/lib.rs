//! Shared, provider-independent Forge interface.
pub mod activity;
mod agent;
pub mod animation;
pub mod bake;
mod bake_obj;
pub mod character;
pub mod edit;
pub mod external;
pub use agent::*;
pub mod recipe_edit;
pub use recipe_edit::create_recipe;
pub mod model;
pub mod modifiers;
mod preservation;
pub mod preview;
mod verify;
pub use verify::{strict, verify};
mod transaction;
pub use transaction::*;
mod project;
pub mod storage;
use anyhow::{Context, Result, ensure};
pub use project::*;
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path, sync::Arc};

pub fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

pub fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path).context("E_IO: cannot open input")?;
    let size = file.metadata()?;
    ensure!(size.is_file(), "E_IO: expected regular file");
    let limit = ronin_gltf::MAX_BYTES as u64;
    ensure!(size.len() <= limit, "E_LIMIT: input larger than 256 MiB");
    let mut bytes = Vec::with_capacity(size.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "E_LIMIT: input changed during read"
    );
    Ok(bytes)
}

/// Keep the caller's storage without moving a large encoded BIN into a new
/// allocation. Slices have to be copied only if the owner is not transferred.
#[derive(Debug)]
pub enum SourceBytes {
    Owned(Vec<u8>),
    Shared(Arc<[u8]>),
}
impl From<Vec<u8>> for SourceBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Owned(bytes)
    }
}
impl From<Arc<[u8]>> for SourceBytes {
    fn from(bytes: Arc<[u8]>) -> Self {
        Self::Shared(bytes)
    }
}
impl From<&[u8]> for SourceBytes {
    fn from(bytes: &[u8]) -> Self {
        Self::Owned(bytes.to_vec())
    }
}
impl std::ops::Deref for SourceBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => bytes,
            Self::Shared(bytes) => bytes,
        }
    }
}
#[derive(Debug)]
pub struct SourceAsset {
    bytes: SourceBytes,
    inspection: std::sync::OnceLock<Value>,
    hash: String,
    json: Value,
    opaque_chunks: bool,
    opaque_extension: bool,
}

impl SourceAsset {
    pub fn parse(bytes: impl Into<SourceBytes>) -> Result<Self> {
        let bytes = bytes.into();
        let (json, raw) = ronin_gltf::borrowed(&bytes)?;
        let opaque_chunks = raw.extra_chunks;
        let opaque_extension = json["extensionsRequired"]
            .as_array()
            .is_some_and(|a| !a.is_empty());
        if opaque_extension {
            // Only permit opaque preservation. Never resolve an external resource or decode
            // compressed data with the core-profile decoder.
            for table in ["buffers", "images"] {
                ensure!(
                    !json[table]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|v| v.get("uri").is_some())),
                    "E_EXTERNAL_UNSUPPORTED: opaque external dependency"
                );
            }
            ensure!(
                json["extensionsRequired"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|key| key.is_string()
                        && json["extensionsUsed"]
                            .as_array()
                            .is_some_and(|used| used.contains(key))),
                "E_EXTENSION: invalid required extensions"
            );
        } else {
            ronin_gltf::validate(&json, raw.bin)?;
        }
        Ok(Self {
            inspection: std::sync::OnceLock::new(),
            hash: hash(&bytes),
            bytes,
            json,
            opaque_chunks,
            opaque_extension,
        })
    }

    pub fn open(path: &Path) -> Result<Self> {
        if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("gltf"))
        {
            return Self::parse(external::pack(path)?);
        }
        Self::parse(read_limited(path)?)
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn json(&self) -> &Value {
        &self.json
    }
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// The document is immutable. Each new revision has a separate cache.
    pub fn inspection(&self) -> Result<&Value> {
        if let Some(info) = self.inspection.get() {
            return Ok(info);
        }
        let fresh = self.report()?;
        Ok(self.inspection.get_or_init(|| fresh))
    }

    pub fn inspect(&self) -> Result<Value> {
        match self.inspection.get() {
            Some(report) => Ok(report.clone()),
            None => self.report(),
        }
    }

    fn report(&self) -> Result<Value> {
        activity::add(|v| v.inspection_builds += 1);
        if self.opaque_extension {
            return Ok(
                json!({"nodes":[],"source_hash":self.hash,"source_bytes":self.bytes.len(),
                "exact_only":true,"extensions_required":self.json["extensionsRequired"],
                "unverified":["scene","extension semantics"]}),
            );
        }
        let mut info = ronin_gltf::inspection::inspect(&self.json, &self.hash)?;
        info["source_hash"] = json!(&self.hash);
        info["source_bytes"] = json!(self.bytes.len());
        info["opaque_chunks"] = json!(self.opaque_chunks);
        if self.opaque_chunks {
            for node in info["nodes"]
                .as_array_mut()
                .context("E_INTERNAL: no node table")?
            {
                node["eligible"] = json!(false);
                node["reason"] = json!("E_OPAQUE_CHUNK");
            }
        }
        Ok(info)
    }
}

pub fn edit_region(input: &Path, edit: Value, out: &Path) -> Result<Value> {
    let source = SourceAsset::open(input)?;
    let command = serde_json::from_value(edit).context("E_CONTRACT: invalid region")?;
    let (bytes, mut report) = character::edit_region(&source, &command)?;
    storage::publish(out, &bytes, false)?;
    report["artifacts"] = json!([out]);
    Ok(report)
}
pub fn capabilities() -> Value {
    let commands = [
        "capabilities",
        "inspect",
        "import",
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        "import.gltf-local",
        "export.obj-static",
        "export.exact",
        "export.strict",
        "verify",
        "bake",
        "build",
        "recipe.set_clip",
        "character.edit_region",
        "create",
        "recipe.set_parameter",
        "recipe.append_modifier",
        "recipe.set_material",
        "preview.cpu",
        "select",
        "extrude_faces",
        "inset",
        "bevel_edges",
        "cut",
        "assign_material",
        "plan",
        "apply",
        "undo",
        "redo",
        "node.scale_local",
    ];
    json!({"gpu_compiled":cfg!(feature="gpu"), "version":env!("CARGO_PKG_VERSION"),"compiled":commands,
        "available":commands, "requires_display":false,
        "limits":{"file_bytes":ronin_gltf::MAX_BYTES,"depth":256,"nodes":100000}})
}

#[derive(Default, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct InspectQuery {
    #[serde(default)]
    pub offset: usize,
    pub limit: Option<usize>,
    pub parent: Option<String>,
    #[serde(default)]
    pub eligible_only: bool,
}

pub fn inspect_page(mut full: Value, query: &InspectQuery) -> Result<Value> {
    let mut nodes = full["nodes"].take();
    let parts = nodes.as_array_mut().context("E_INTERNAL: missing nodes")?;
    if let Some(id) = &query.parent {
        let parent = parts
            .iter()
            .find(|p| p["id"] == *id)
            .context("E_SELECTION: parent id not found")?["index"]
            .clone();
        parts.retain(|n| n["parent"] == parent);
    }
    if query.eligible_only {
        parts.retain(|n| n["eligible"] == true);
    }
    let total = parts.len();
    let limit = query.limit.unwrap_or(64);
    ensure!(limit > 0 && limit <= 256, "E_LIMIT: limit must be 1..256");
    ensure!(query.offset <= total, "E_CONTRACT: offset exceeds total");
    let mut end = total.min(query.offset + limit);
    if query.offset > 0 || end < total || serde_json::to_vec(&full)?.len() > 32768 {
        full = json!({"revision":full["revision"],"generation":full["generation"],"source_hash":full["source_hash"],"source_bytes":full["source_bytes"],
            "triangles":full["triangles"],"summary_only":true});
    }
    loop {
        full["nodes"] = json!(&parts[query.offset..end]);
        full["page"] =
            json!({"offset":query.offset,"total":total,"next":(end<total).then_some(end)});
        if serde_json::to_vec(&full)?.len() <= 62000 {
            return Ok(full);
        }
        ensure!(
            end > query.offset + 1,
            "E_LIMIT: one record exceeds response budget"
        );
        end = query.offset + (end - query.offset) / 2;
    }
}

#[test]
fn paginated_filter_is_by_id() {
    let input = json!({"nodes":[{"name":"root","id":"r","index":1},
        {"eligible":true,"id":"a","parent":1},{"eligible":false,"id":"b","parent":1},
        {"eligible":true,"id":"c","parent":1}]});
    let mut q = InspectQuery {
        parent: Some("r".into()),
        eligible_only: true,
        limit: Some(1),
        ..Default::default()
    };
    let a = inspect_page(input.clone(), &q).unwrap();
    assert_eq!(a["page"]["next"], 1);
    assert_eq!(a["nodes"][0]["id"], "a");
    q.offset = 1;
    let b = inspect_page(input, &q).unwrap();
    assert!(b["page"]["next"].is_null());
    assert_eq!(b["nodes"][0]["id"], "c");
}
