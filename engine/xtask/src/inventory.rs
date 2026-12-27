//! A reproducible inventory for ADRs. No checkout paths or machine identifiers.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, process::Command};

pub fn resolve() -> Result<Value> {
    let settings = Command::new("rustc").arg("-vV").output()?;
    ensure!(settings.status.success(), "rustc -vV failed");
    let version = String::from_utf8(settings.stdout)?;
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .context("target")?;
    let metadata = Command::new("cargo")
        .args([
            "metadata",
            "--format-version=1",
            "--locked",
            "--offline",
            "--filter-platform",
            host,
        ])
        .output()?;
    ensure!(
        metadata.status.success(),
        "cargo metadata failed. Fetch dependencies for {host} first"
    );
    let report: Value = serde_json::from_slice(&metadata.stdout)?;
    let mut packages = Vec::new();
    for p in report["packages"].as_array().context("cargo packages")? {
        let local = p["source"].is_null();
        ensure!(
            local || p["license"].is_string() || p["license_file"].is_string(),
            "undeclared license for {}",
            p["name"]
        );
        packages.push(json!({"name":p["name"],"version":p["version"],"rust":p["rust_version"],"local":local,"license":p["license"],"license_file":p["license_file"].is_string()}));
    }
    packages.sort_by_cached_key(|p| (p["name"].to_string(), p["version"].to_string()));
    Ok(
        json!({"schema_version":1,"platform":host,"rustc":version.lines().next(),"lock_blake3":blake3::hash(&fs::read("Cargo.lock")?).to_hex().to_string(),"packages":packages}),
    )
}
