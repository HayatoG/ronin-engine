//! R19 exercises the packaged executable as an external user. The authoring
//! process can see the workspace. The installed player receives no such access.
#[cfg(not(target_os = "macos"))]
use anyhow::Result;
#[cfg(not(target_os = "macos"))]
use serde_json::Value;
#[cfg(not(target_os = "macos"))]
use std::path::Path;

#[cfg(target_os = "macos")]
mod audit;
#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
mod host;
#[cfg(target_os = "macos")]
pub use host::verify;

#[cfg(not(target_os = "macos"))]
pub fn verify(_: &Path) -> Result<Value> {
    anyhow::bail!("E_SANDBOX_UNAVAILABLE: R19 desktop proof requires macOS sandbox-exec and Metal")
}
