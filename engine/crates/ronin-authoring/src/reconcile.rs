//! Compare independently validated intentions against one locked base. The
//! result is an ordinary batch for plan/apply. The source journal never commits.
mod impact;
mod proof;
pub use proof::verify;

use crate::{Batch, Mode, execute, journal::Journal};
use anyhow::{Result, ensure};
use impact::{Graph, Impact};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn documents(root: &Path, dir: &str, suffix: &str) -> Result<Vec<String>> {
    let path = root.join(dir);
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let mut ids = vec![];
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("E_PATH: {dir}"))?;
        if let Some(id) = name.strip_suffix(suffix) {
            ensure!(
                entry.file_type()?.is_file() && ids.len() < 1024,
                "E_LIMIT: invalid {dir} collection"
            );
            ids.push(id.to_owned());
        }
    }
    ids.sort();
    Ok(ids)
}

/// Stable scenario order and a bounded summary. The entire scenario runs,
/// including assertions at intermediate ticks and forbidden contacts.
fn retest(root: &Path) -> Result<Vec<Value>> {
    let ids = documents(root, "tests", ".json")?;
    ensure!(ids.len() <= 64, "E_LIMIT: at most 64 acceptance scenarios");
    let mut tests = vec![];
    for id in ids {
        let test = ronin_testkit::load(root, &id)?;
        let report = ronin_testkit::Run::play(root, &test)?.report;
        let failure = report["assertions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["ok"] == false);
        tests.push(
            json!({"id":id,"seed":test.seed,"input_hash":report["input_hash"],
            "revision":report["revision"],"ticks":test.max_ticks,"ok":report["ok"],
            "code":report["code"],"first_failure":failure}),
        );
    }
    Ok(tests)
}

/// The outer journal holds the project's generation. A private copy has a
/// fresh, empty history. Translate only the shadow request's generation.
fn trial<T>(
    base: &Journal,
    batch: &Batch,
    inspect: impl FnOnce(&Path) -> Result<T>,
) -> Result<(String, Value, T)> {
    let scratch = Journal::open(base.dir())?;
    let dir = scratch.dir();
    let mut local = batch.clone();
    local.expected_revision = scratch.revision(&ronin_project::load(dir)?.revision);
    let report = execute(dir, Mode::Apply, &local, None)?;
    let revision = base.next_revision(&ronin_project::load(dir)?.revision);
    Ok((revision, report["changed"].clone(), inspect(dir)?))
}

/// No receipt or project files are published. A successful response is valid
/// only at the named base, like any other optimistic authoring request.
pub fn reconcile(root: &Path, left: &Batch, right: &Batch, request_id: &str) -> Result<Value> {
    let base = Journal::open(root)?;
    let project = ronin_project::load(base.dir())?;
    let revision = base.revision(&project.revision);
    ensure!(
        left.project_id == project.id && right.project_id == project.id,
        "E_PROJECT: reconcile needs one project"
    );
    ensure!(
        left.session_id.is_none() && right.session_id.is_none(),
        "E_SESSION: reconcile requires file batches"
    );
    ensure!(
        left.operations.len() + right.operations.len() <= 256,
        "E_LIMIT: combined batch exceeds 256 operations"
    );
    ensure!(
        request_id != left.request_id && request_id != right.request_id,
        "E_IDEMPOTENCY: use a new request_id for the combined batch"
    );
    let mut reply = json!({"schema_version":1,"ok":false,"code":"E_REVISION_CONFLICT",
        "request_id":request_id,"project_id":project.id,"revision":revision,
        "published":false,"changed":[],"conflicts":[],"batch":null,"tests":[]});
    if left.expected_revision != revision || right.expected_revision != revision {
        reply["conflicts"] = json!([{"kind":"project","id":project.id,"reason":"base_revision",
            "left":left.expected_revision,"right":right.expected_revision,"current":revision}]);
        return Ok(reply);
    }
    let graph = Graph::load(base.dir())?;
    let independent = |batch: &Batch| {
        trial(&base, batch, |dir| {
            Impact::derive(batch, &graph, &Graph::load(dir)?)
        })
    };
    let (a, _, first) = independent(left)?;
    let (b, _, second) = independent(right)?;
    reply["candidate_revisions"] = json!({"left":a,"right":b});
    let conflicts = first.conflicts(&second);
    if !conflicts.is_empty() {
        reply["code"] = json!("E_RECONCILE_CONFLICT");
        reply["conflicts"] = json!(conflicts);
        return Ok(reply);
    }
    let mut combined = left.clone();
    combined.request_id = request_id.to_owned();
    combined.operations.extend(right.operations.iter().cloned());
    let fingerprint = ronin_core::digest(&(Mode::Apply, &combined))?;
    ensure!(
        base.previous(request_id, &fingerprint)?.is_none(),
        "E_IDEMPOTENCY: request already published"
    );
    let (proposed, changed, tests) = trial(&base, &combined, retest)?;
    ensure!(
        ronin_project::load(root)?.revision == project.revision,
        "E_REVISION_CONFLICT: base changed during reconciliation"
    );
    reply["proposed_revision"] = json!(proposed);
    reply["changed"] = changed;
    let code = if tests.is_empty() {
        "E_RECONCILE_UNVERIFIED"
    } else if !tests.iter().all(|t| t["ok"] == true) {
        "E_RECONCILE_TEST"
    } else {
        reply["batch"] = serde_json::to_value(combined)?;
        reply["ok"] = json!(true);
        "OK"
    };
    reply["tests"] = Value::Array(tests);
    reply["code"] = json!(code);
    Ok(reply)
}
