//! A job selects one precompiled input scenario. Only the parent writes
//! artifacts. The same verified snapshot enters the OS sandbox.
use anyhow::Result;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, sync::atomic::AtomicBool};

#[cfg(target_os = "macos")]
mod proof;
#[cfg(target_os = "macos")]
mod worker;
#[cfg(target_os = "macos")]
pub use proof::verify;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum Action {
    #[serde(rename = "scenario.run")]
    Scenario,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Host {
    #[schemars(regex(pattern = "^macos$"))]
    os: String,
    arch: String,
    engine_version: String,
    #[schemars(regex(pattern = "^sandbox-exec$"))]
    backend: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Limits {
    #[schemars(range(min = 1, max = 1))]
    workers: u32,
    #[schemars(range(min = 1, max = 1800))]
    max_ticks: u64,
    #[schemars(range(min = 268435456, max = 268435456))]
    max_snapshot_bytes: u64,
    #[schemars(range(min = 4096, max = 4096))]
    max_files: usize,
    #[schemars(range(min = 65536, max = 65536))]
    max_stdout_bytes: u64,
    network: bool,
    gpu: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
struct Hash(#[schemars(regex(pattern = "^[0-9a-f]{64}$"))] String);

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Hashes {
    executable: Hash,
    project: Hash,
    scenario: Hash,
    inputs: Hash,
    assets: Hash,
    script: Hash,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Job {
    #[schemars(range(min = 1, max = 1))]
    schema_version: u32,
    job_id: Hash,
    action: Action,
    #[schemars(length(min = 1, max = 128), regex(pattern = "^[a-zA-Z0-9_-]+$"))]
    scenario: String,
    scene: String,
    seed: u64,
    platform: Host,
    hashes: Hashes,
    resources: Limits,
    #[schemars(range(min = 1, max = 120000))]
    timeout_ms: u64,
    expected_artifacts: [String; 3],
}

/// The action, artifact names and resource policy are closed in both the
/// published schema and the execution-time comparison against a fresh job.
pub fn schema() -> Value {
    let mut value = json!(schemars::schema_for!(Job));
    value["properties"]["expected_artifacts"] =
        json!({"const":["job.json","report.json","receipt.json"]});
    for key in ["network", "gpu"] {
        value["$defs"]["Limits"]["properties"][key] = json!({"const":false});
    }
    value
}

#[cfg(target_os = "macos")]
pub fn create(root: &Path, scenario: &str, seed: Option<u64>, timeout_ms: u64) -> Result<Value> {
    let (job, _) = worker::prepare(root, scenario, seed, timeout_ms)?;
    Ok(serde_json::to_value(job)?)
}

#[cfg(target_os = "macos")]
pub fn run(root: &Path, job: &Value, out: &Path, cancel: &AtomicBool) -> Result<Value> {
    worker::execute(root, job, out, cancel, |_| {})
}

#[cfg(not(target_os = "macos"))]
fn unavailable() -> Result<Value> {
    anyhow::bail!("E_SANDBOX_UNAVAILABLE: local job execution requires the macOS isolation backend")
}
#[cfg(not(target_os = "macos"))]
pub fn create(_: &Path, _: &str, _: Option<u64>, _: u64) -> Result<Value> {
    unavailable()
}
#[cfg(not(target_os = "macos"))]
pub fn run(_: &Path, _: &Value, _: &Path, _: &AtomicBool) -> Result<Value> {
    unavailable()
}
#[cfg(not(target_os = "macos"))]
pub fn verify(_: &Path) -> Result<Value> {
    unavailable()
}

#[cfg(test)]
mod tests;
