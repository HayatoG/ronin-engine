//! Single editing entry point for CLI, IPC and MCP. A journal holds a private
//! project until the entire requested revision has been validated.
pub mod journal;
pub mod reconcile;
pub mod scene;
mod validate;

use anyhow::{Context, Result, ensure};
use journal::Journal;
use ronin_forge_bridge::editor;
use ronin_game::Game;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Plan,
    Apply,
    Undo,
    Redo,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub project_id: String,
    pub request_id: String,
    pub expected_revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub operations: Vec<Operation>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Operation {
    Forge(editor::Operation),
    Scene(scene::Operation),
    Bind(Bind),
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Bind {
    #[serde(rename = "asset.rebuild_and_bind")]
    Rebuild { asset_id: String, scope: String },
}
pub fn schema() -> Value {
    json!(schemars::schema_for!(Batch))
}

pub fn inspect(root: &Path, id: &str) -> Result<Value> {
    let journal = Journal::open(root)?;
    let project = ronin_project::load(root)?;
    let mut description = editor::inspect(root, id)?;
    description["project_id"] = json!(project.id);
    description["revision"] = json!(journal.revision(&project.revision));
    Ok(description)
}

pub fn revision(root: &Path) -> Result<String> {
    let journal = Journal::open(root)?;
    Ok(journal.revision(&ronin_project::load(root)?.revision))
}

pub fn execute(root: &Path, mode: Mode, batch: &Batch, active: Option<&mut Game>) -> Result<Value> {
    execute_with(root, mode, batch, active, |_| Ok(()))
}

/// Prepare GPU uploads or other application-specific resources using only the
/// private candidate. On error, neither the disk nor the session is published.
pub fn execute_with(
    root: &Path,
    mode: Mode,
    batch: &Batch,
    active: Option<&mut Game>,
    mut prepare: impl FnMut(&Game) -> Result<()>,
) -> Result<Value> {
    let mut journal = Journal::open(root)?;
    let id = &batch.request_id;
    ensure!(
        batch.schema_version == 1
            && !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')),
        "E_CONTRACT: expected v1 batch with request_id"
    );
    let history = matches!(mode, Mode::Undo | Mode::Redo);
    ensure!(
        history == batch.operations.is_empty() && batch.operations.len() <= 256,
        "E_BATCH: expected 1..256 operations for plan/apply, none for undo/redo"
    );
    let fingerprint = ronin_core::digest(&(mode, batch))?;
    if mode != Mode::Plan
        && let Some(reply) = journal.previous(id, &fingerprint)?
    {
        return Ok(reply);
    }
    let before = ronin_project::load(root)?;
    ensure!(
        before.id == batch.project_id,
        "E_PROJECT: request for another project"
    );
    let expected = journal.revision(&before.revision);
    ensure!(
        batch.expected_revision == expected,
        "E_REVISION_CONFLICT: expected {}, current {expected}",
        batch.expected_revision
    );
    if let Some(game) = active.as_ref() {
        ensure!(
            game.project.revision == before.revision,
            "E_STALE_SESSION: reload the active world"
        );
    }
    let mut changed = BTreeSet::new();
    let mut effects = Vec::new();
    if history {
        journal.history(mode == Mode::Redo)?;
    } else {
        let dir = journal.dir();
        for (index, op) in batch.operations.iter().enumerate() {
            let response: Result<Value> = (|| match op {
                Operation::Scene(action) => scene::apply(dir, action),
                Operation::Forge(action) => {
                    let report = editor::apply(dir, action)?;
                    changed.insert(action.asset_id().to_owned());
                    Ok(report)
                }
                Operation::Bind(Bind::Rebuild { asset_id, scope }) => {
                    ensure!(
                        scope == "all_instances" && changed.contains(asset_id),
                        "E_BIND: use all_instances after editing this asset, or fork and bind locally"
                    );
                    Ok(json!({"asset_id":asset_id,"scope":scope,"op":"asset.rebuild_and_bind"}))
                }
            })();
            effects.push(response.with_context(|| format!("operations[{index}]"))?);
        }
    }
    let mut next = ronin_project::load(journal.dir())?;
    let revision = journal.next_revision(&next.revision);
    let report = validate::candidate(journal.dir(), &before, &mut next)?;
    let world = active
        .as_deref()
        .map(|game| game.edited(root, journal.dir(), next.clone()))
        .transpose()?;
    if let Some(ref game) = world {
        prepare(game)?;
    }
    let diff = journal.diff()?;
    ensure!(
        diff.as_array().is_some_and(|files| !files.is_empty()),
        "E_NO_CHANGE: identical documents"
    );
    let plan = mode == Mode::Plan;
    let result = json!({"ok":true,"mode":mode,"project_id":next.id,"request_id":id,
        "revision_before":expected,"revision":if plan{&expected}else{&revision},
        "proposed_revision":revision,"changed":diff,"effects":effects,
        "active_tick":world.as_ref().map(Game::tick),"validation":report});
    if !plan {
        ensure!(
            ronin_project::load(root)?.revision == before.revision,
            "E_REVISION_CONFLICT: root changed during staging"
        );
        journal.commit(id, &fingerprint, &result)?;
        if let (Some(target), Some(candidate)) = (active, world) {
            *target = candidate;
        }
    }
    Ok(result)
}
