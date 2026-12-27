//! Serializable Forge authoring state. Paths always refer to the original,
//! immutable content, even when a later edit reorders or renames a resource.
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;
const IMPORT_VERSION: u32 = 1;
const MAX_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForgeDocument {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    #[schemars(range(min = 1, max = 1))]
    pub import_version: u32,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    pub source_hash: String,
    #[schemars(regex(pattern = r"^\.forge/sources/[0-9a-f]{64}\.glb$"))]
    pub source_path: String,
    /// Original JSON pointer to persistent ID, including nested resources.
    pub ids: BTreeMap<String, String>,
    pub parameters: BTreeMap<String, Value>,
    pub dependencies: BTreeMap<String, Vec<String>>,
    pub operations: Vec<Value>,
    pub undo: Vec<Vec<Value>>,
    pub redo: Vec<Vec<Value>>,
    pub generation: u64,
    pub parent_revision: Option<String>,
    pub revision: String,
}

fn source_path(hash: &str) -> String {
    format!(".forge/sources/{hash}.glb")
}

fn check_hash(hash: &str) -> Result<()> {
    ensure!(
        hash.len() == 64
            && hash
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
        "E_SOURCE_HASH: expected a lowercase BLAKE3 digest"
    );
    Ok(())
}

fn items<'a>(parent: &'a Value, key: &str) -> Result<&'a [Value]> {
    match parent.get(key) {
        None => Ok(&[]),
        Some(v) => v
            .as_array()
            .map(Vec::as_slice)
            .with_context(|| format!("E_SOURCE: expected array {key}")),
    }
}

// Number nested objects in source traversal order, independently per kind.
// The numbers never come from an edited scene.
fn identities(hash: &str, source: &Value) -> Result<BTreeMap<String, String>> {
    ensure!(source.is_object(), "E_SOURCE: missing JSON object");
    let mut ids = BTreeMap::new();
    let mut counts = BTreeMap::new();
    let mut add = |kind: &'static str, path: String| {
        let index = counts.entry(kind).or_insert(0usize);
        ids.insert(path, format!("{kind}_{hash}_{index}"));
        *index += 1;
    };
    for (array, kind) in [
        ("scenes", "scene"),
        ("nodes", "node"),
        ("meshes", "mesh"),
        ("materials", "material"),
        ("images", "image"),
        ("textures", "texture"),
        ("samplers", "sampler"),
        ("skins", "skin"),
        ("animations", "animation"),
        ("cameras", "camera"),
        ("accessors", "accessor"),
        ("bufferViews", "buffer_view"),
        ("buffers", "buffer"),
    ] {
        for (i, item) in items(source, array)?.iter().enumerate() {
            let path = format!("/{array}/{i}");
            add(kind, path.clone());
            match array {
                "meshes" => {
                    for (j, primitive) in items(item, "primitives")?.iter().enumerate() {
                        let primitive_path = format!("{path}/primitives/{j}");
                        add("primitive", primitive_path.clone());
                        for k in 0..items(primitive, "targets")?.len() {
                            add("morph", format!("{primitive_path}/targets/{k}"));
                        }
                    }
                }
                "animations" => {
                    for (key, subkind) in
                        [("channels", "channel"), ("samplers", "animation_sampler")]
                    {
                        for j in 0..items(item, key)?.len() {
                            add(subkind, format!("{path}/{key}/{j}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(ids)
}

#[derive(Deserialize)]
struct Version {
    schema_version: u64,
}

/// The v0 fixture represented an import only. Reject extra fields so migrating
/// an old document cannot silently discard edits or history.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportV0 {
    schema_version: u32,
    source_hash: String,
    source_path: String,
    ids: BTreeMap<String, String>,
}

impl ForgeDocument {
    /// The caller must supply the hash and JSON of the same validated GLB.
    pub fn new(hash: &str, json: &Value) -> Result<Self> {
        check_hash(hash)?;
        Self::from_import(hash, identities(hash, json)?)
    }

    fn from_import(hash: &str, ids: BTreeMap<String, String>) -> Result<Self> {
        let mut doc = Self {
            schema_version: SCHEMA_VERSION,
            import_version: IMPORT_VERSION,
            source_hash: hash.into(),
            source_path: source_path(hash),
            ids,
            parameters: BTreeMap::new(),
            dependencies: BTreeMap::new(),
            operations: vec![],
            undo: vec![],
            redo: vec![],
            generation: 0,
            parent_revision: None,
            revision: String::new(),
        };
        doc.revision = doc.compute_revision(0, None)?;
        Ok(doc)
    }

    /// Decode and migrate in memory. Validate the actual source separately
    /// before using the result to apply operations or export.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_BYTES,
            "E_LIMIT: document exceeds 256 MiB"
        );
        let v: Version =
            serde_json::from_slice(bytes).context("E_SCHEMA: expected document version")?;
        let doc = match v.schema_version {
            0 => {
                let old: ImportV0 =
                    serde_json::from_slice(bytes).context("E_SCHEMA: invalid import v0")?;
                check_hash(&old.source_hash)?;
                ensure!(
                    old.schema_version == 0 && old.source_path == source_path(&old.source_hash),
                    "E_SOURCE_PATH: invalid v0 path"
                );
                Self::from_import(&old.source_hash, old.ids)?
            }
            1 => serde_json::from_slice(bytes).context("E_SCHEMA: invalid ForgeDocument")?,
            version => bail!("E_VERSION: unsupported document schema {version}"),
        };
        doc.validate()?;
        Ok(doc)
    }

    /// Recompute the source's identity table from the immutable original.
    pub fn validate_source(&self, hash: &str, json: &Value) -> Result<()> {
        self.validate()?;
        ensure!(
            hash == self.source_hash,
            "E_SOURCE_HASH: restore the original GLB"
        );
        ensure!(
            self.ids == identities(hash, json)?,
            "E_ID_MAP: mismatched original resources"
        );
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == SCHEMA_VERSION && self.import_version == IMPORT_VERSION,
            "E_VERSION: incompatible import version"
        );
        check_hash(&self.source_hash)?;
        ensure!(
            self.source_path == source_path(&self.source_hash),
            "E_SOURCE_PATH: unexpected source location"
        );
        if self.generation == 0 {
            ensure!(
                self.parent_revision.is_none()
                    && self.operations.is_empty()
                    && self.undo.is_empty()
                    && self.redo.is_empty()
                    && self.parameters.is_empty()
                    && self.dependencies.is_empty(),
                "E_REVISION: invalid initial state"
            );
        } else {
            ensure!(
                self.parent_revision
                    .as_ref()
                    .is_some_and(|s| !s.is_empty() && s != &self.revision),
                "E_REVISION: missing previous revision"
            );
        }
        ensure!(
            self.compute_revision(self.generation, self.parent_revision.as_deref())?
                == self.revision,
            "E_REVISION: document has been modified"
        );
        Ok(())
    }

    fn compute_revision(&self, generation: u64, parent: Option<&str>) -> Result<String> {
        let mut h = blake3::Hasher::new();
        serde_json::to_writer(
            &mut h,
            &(
                "ronin-forge-document",
                self.import_version,
                &self.source_hash,
                generation,
                parent,
                &self.parameters,
                &self.dependencies,
                &self.operations,
                &self.undo,
                &self.redo,
            ),
        )?;
        Ok(format!("rev_{}", h.finalize().to_hex()))
    }

    /// Seal a private, already validated candidate once, including undo/redo.
    /// The facade must check the expected revision under its write lock.
    pub fn advance_revision(&mut self) -> Result<()> {
        let next = self
            .generation
            .checked_add(1)
            .context("E_LIMIT: generation exhausted")?;
        let revision = self.compute_revision(next, Some(&self.revision))?;
        self.parent_revision = Some(std::mem::replace(&mut self.revision, revision));
        self.generation = next;
        Ok(())
    }
}

pub mod recipe;
