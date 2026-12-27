//! Validate an entire candidate before publishing the manifest. A lock file is
//! stable across renames of that manifest, so another process sees the new head.
use crate::{
    ForgeDocument, Project, SourceAsset,
    edit::{EditBatch, Operation, scales},
    read_limited, storage,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
};

pub type Scales = BTreeMap<usize, [f32; 3]>;

pub fn read_batch(path: &Path) -> Result<EditBatch> {
    let input = read_limited(path)?;
    ensure!(
        input.len() <= 1024 * 1024,
        "E_LIMIT: edit file exceeds 1 MiB"
    );
    serde_json::from_value(ronin_gltf::parse_json(&input)?).context("E_CONTRACT: invalid batch")
}

fn values(src: &SourceAsset, doc: &ForgeDocument) -> Result<Scales> {
    if doc.operations.is_empty() {
        return Ok(Scales::new());
    }
    let ops: Vec<Operation> =
        serde_json::from_value(json!(doc.operations)).context("E_CONTRACT: invalid history")?;
    scales(src, &ops)
}

fn materialize(source: &SourceAsset, map: &Scales) -> Result<Vec<u8>> {
    if map.is_empty() {
        return Ok(source.bytes().to_vec());
    }
    let bytes = ronin_gltf::rewrite_scales(source.bytes(), map)?;
    let (doc, raw) = ronin_gltf::borrowed(&bytes)?;
    ronin_gltf::validate(&doc, raw.bin)?;
    ensure!(
        raw.bin == ronin_gltf::split(source.bytes())?.bin,
        "E_PRESERVATION: BIN changed"
    );
    let mut expected = source.json().clone();
    for (&index, &scale) in map {
        expected["nodes"][index]["scale"] = json!(scale);
        let written: [f32; 3] = serde_json::from_value(doc["nodes"][index]["scale"].clone())?;
        ensure!(written == scale, "E_PRESERVATION: /nodes/{index}/scale");
        expected["nodes"][index]["scale"] = doc["nodes"][index]["scale"].clone();
    }
    ensure!(doc == expected, "E_PRESERVATION: changed outside scale");
    Ok(bytes)
}

impl Project {
    pub fn scales(&self) -> Result<Scales> {
        values(&self.source, &self.document)
    }
    pub fn edited_bytes(&self) -> Result<Vec<u8>> {
        materialize(&self.source, &self.scales()?)
    }
    fn prepare(&self, action: Action<'_>) -> Result<(ForgeDocument, Value)> {
        let start = crate::activity::Activity::snapshot();
        let mut doc = self.document.clone();
        let previous = doc.revision.clone();
        match action {
            Action::Edit(batch) => {
                batch.validate(&previous)?;
                ensure!(
                    doc.operations.len() + batch.operations.len() <= 256,
                    "E_LIMIT: project operation history"
                );
                doc.undo.push(doc.operations.clone());
                if doc.undo.len() > 32 {
                    doc.undo.remove(0);
                }
                doc.redo.clear();
                for op in &batch.operations {
                    doc.operations.push(serde_json::to_value(op)?);
                }
            }
            Action::History(expected, redo) => {
                ensure!(
                    previous == expected,
                    "E_REVISION_CONFLICT: reload the project"
                );
                let (from, to) = if redo {
                    (&mut doc.redo, &mut doc.undo)
                } else {
                    (&mut doc.undo, &mut doc.redo)
                };
                let next = from.pop().context("E_HISTORY: empty history")?;
                to.push(std::mem::replace(&mut doc.operations, next));
            }
        }
        let before = self.scales()?;
        let after = values(&self.source, &doc)?;
        let changed: std::collections::BTreeSet<_> = before
            .keys()
            .chain(after.keys())
            .filter(|i| before.get(i) != after.get(i))
            .map(|i| format!("/nodes/{i}/scale"))
            .collect();
        let staged = materialize(&self.source, &after)?;
        crate::activity::add(|v| v.materialized_bytes += staged.len() as u64);
        if !after.is_empty() {
            crate::strict(&self.source, &staged, &after)?;
        }
        doc.advance_revision()?;
        doc.validate_source(self.source.hash(), self.source.json())?;
        let mut metrics = serde_json::to_value(start.since())?;
        metrics["output_bytes"] = json!(staged.len());
        let result = json!({"revision_before":previous,"revision":doc.revision,"changed":changed,
            "preserved":["BIN","JSON outside changed paths"],"losses":[],"artifacts":[],"diagnostics":[],
            "unverified":["between samples","Khronos"],"metrics":metrics,"hash":crate::hash(&staged),"scales":after});
        Ok((doc, result))
    }
}

enum Action<'a> {
    Edit(&'a EditBatch),
    History(&'a str, bool),
}

pub fn plan(path: &Path, batch: &EditBatch) -> Result<Value> {
    let project = Project::open(path)?;
    let (_, mut result) = project.prepare(Action::Edit(batch))?;
    result["proposed_revision"] = result["revision"].take();
    result["revision"] = json!(project.document.revision);
    result["published"] = json!(false);
    Ok(result)
}

fn commit(path: &Path, action: Action<'_>) -> Result<Value> {
    let dir = path
        .parent()
        .context("E_IO: bad project path")?
        .join(".forge");
    let lock_path = dir.join("write.lock");
    ensure!(
        !dir.is_symlink() && !lock_path.is_symlink(),
        "E_PERMISSION: lock path"
    );
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    crate::write_lock(&lock)?;
    let project = Project::open(path)?;
    let (doc, mut result) = project.prepare(action)?;
    let candidate = serde_json::to_vec_pretty(&doc)?;
    ensure!(
        candidate.len() <= 16 * 1024 * 1024,
        "E_LIMIT: history exceeds 16 MiB"
    );
    ForgeDocument::decode(&candidate)?
        .validate_source(project.source.hash(), project.source.json())?;
    let backup = dir
        .join("revisions")
        .join(format!("{}.forge.json", project.document.revision));
    let old = serde_json::to_vec_pretty(&project.document)?;
    if backup.try_exists()? {
        ensure!(
            read_limited(&backup)? == old,
            "E_REVISION_CONFLICT: invalid checkpoint"
        );
    } else {
        if let Some(parent) = backup.parent().filter(|dir| dir.exists()) {
            let size = fs::read_dir(parent)?.try_fold(0u64, |sum, item| -> Result<_> {
                Ok(sum.saturating_add(item?.metadata()?.len()))
            })?;
            ensure!(
                size + old.len() as u64 <= 256 * 1024 * 1024,
                "E_LIMIT: checkpoint quota"
            );
        }
        storage::publish(&backup, &old, false)?;
    }
    storage::publish(path, &candidate, true)?;
    result["published"] = json!(true);
    Ok(result)
}

pub fn apply(path: &Path, batch: &EditBatch) -> Result<Value> {
    commit(path, Action::Edit(batch))
}
pub fn history(path: &Path, expected: &str, redo: bool) -> Result<Value> {
    commit(path, Action::History(expected, redo))
}
