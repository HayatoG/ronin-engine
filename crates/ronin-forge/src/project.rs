//! A portable imported project. The manifest is the publication point.
use crate::{SourceAsset, read_limited, storage};
use anyhow::{Context, Result, ensure};
pub use ronin_document::ForgeDocument;
use serde_json::{Value, json};
use std::path::Path;

pub struct Project {
    pub document: ForgeDocument,
    pub source: SourceAsset,
}

impl Project {
    pub fn open(path: &Path) -> Result<Self> {
        let manifest = read_limited(path)?;
        ronin_gltf::parse_json(&manifest)?;
        let document = ForgeDocument::decode(&manifest)?;
        let source = SourceAsset::parse(storage::load_source(path, &document.source_hash)?)?;
        document.validate_source(source.hash(), source.json())?;
        Ok(Self { document, source })
    }

    pub fn inspect(&self) -> Result<Value> {
        let map = self.scales()?;
        let mut result = if map.is_empty() {
            self.source.inspect()?
        } else {
            let (doc, _) = ronin_gltf::parse(&self.edited_bytes()?)?;
            ronin_gltf::inspection::inspect(&doc, self.source.hash())?
        };
        for (i, node) in result["nodes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let original = &self.source.json()["nodes"][i];
            node["scale"] = if let Some(scale) = map.get(&i) {
                json!(scale)
            } else {
                original
                    .get("scale")
                    .cloned()
                    .unwrap_or_else(|| json!([1.0, 1.0, 1.0]))
            };
        }
        result["revision"] = json!(self.document.revision);
        result["generation"] = json!(self.document.generation);
        Ok(result)
    }
}

pub fn inspect(path: &Path) -> Result<Value> {
    if path.extension().is_some_and(|s| s == "json") {
        let doc = ronin_gltf::parse_json(&read_limited(path)?)?;
        if doc.get("nodes").is_some() && doc.get("source_hash").is_none() {
            crate::model::inspect_recipe(
                &serde_json::from_value(doc).context("E_CONTRACT: recipe")?,
            )
        } else {
            Project::open(path)?.inspect()
        }
    } else {
        SourceAsset::open(path)?.inspect()
    }
}

pub fn import(input: &Path, out: &Path) -> Result<Value> {
    ensure!(
        out.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.ends_with(".forge.json")),
        "E_CONTRACT: project must end in .forge.json"
    );
    ensure!(!out.try_exists()?, "E_DESTINATION_EXISTS: project exists");
    let external = input
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("gltf"));
    let source = SourceAsset::open(input)?;
    let document = ForgeDocument::new(source.hash(), source.json())?;
    let bytes = serde_json::to_vec_pretty(&document)?;
    ForgeDocument::decode(&bytes)?.validate_source(source.hash(), source.json())?;
    storage::store_source(out, source.hash(), source.bytes())?;
    storage::publish(out, &bytes, false)?;
    Ok(
        json!({"revision_before":null,"revision":document.revision,"source_hash":source.hash(),
        "changed":["/"],"preserved":[if external{"packed_glb"}else{"source"}],
        "losses":if external{vec!["external_file_layout","json_formatting"]}else{vec![]},
        "unverified":["external_validation"],
        "diagnostics":[],"artifacts":[out,document.source_path]}),
    )
}

pub fn export(project: &Path, policy: &str, out: &Path) -> Result<Value> {
    if crate::is_recipe(project)? {
        ensure!(policy == "strict", "E_CONTRACT: new assets use strict");
        let mut result = crate::model::build(project, out)?;
        result["policy"] = json!(policy);
        return Ok(result);
    }
    let project = Project::open(project)?;
    if policy == "strict" {
        let map = project.scales()?;
        ensure!(
            !map.is_empty(),
            "E_PRESERVATION: use exact for an unchanged source"
        );
        let bytes = project.edited_bytes()?;
        let mut report = crate::strict(&project.source, &bytes, &map)?;
        storage::publish(out, &bytes, false)?;
        report["artifacts"] = json!([out]);
        report["revision_before"] = json!(project.document.parent_revision);
        report["revision"] = json!(project.document.revision);
        return Ok(report);
    }
    ensure!(policy == "exact", "E_CONTRACT: expected exact or strict");
    ensure!(
        project.document.operations.is_empty(),
        "E_PRESERVATION: exact prohibits edits"
    );
    let bytes = project.source.bytes();
    storage::publish(out, bytes, false)?;
    Ok(
        json!({"revision_before":project.document.revision,"revision":project.document.revision,
        "policy":policy,"source_hash":project.source.hash(),"hash":project.source.hash(),
        "changed":[],"preserved":["all_bytes"],"losses":[],"unverified":["external_validation"],
        "diagnostics":[],"artifacts":[out],"metrics":{"bytes":bytes.len()}}),
    )
}
