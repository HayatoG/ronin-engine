//! Process boundary for evaluating an already built scenario from an unknown
//! project. This path never starts an authoring tool or imports a package.
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod snapshot;
#[cfg(target_os = "macos")]
pub use macos::{check_child, run};
#[cfg(target_os = "macos")]
pub(crate) use {
    macos::staged,
    snapshot::{FILES, Snapshot, TOTAL},
};

#[cfg(not(target_os = "macos"))]
pub fn run(_root: &Path, _scenario: &str) -> Result<Value> {
    anyhow::bail!("E_SANDBOX_UNAVAILABLE: no process isolation backend on this platform")
}
#[cfg(not(target_os = "macos"))]
pub fn check_child(_root: &Path) -> Result<()> {
    anyhow::bail!("E_SANDBOX_UNAVAILABLE: no process isolation backend on this platform")
}
