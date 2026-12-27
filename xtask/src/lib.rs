//! Shared release and validation tasks.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::process::Command;

/// Produce a machine-readable inventory without leaking absolute source paths.
pub fn inventory() -> Result<Value> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--locked"])
        .output()?;
    ensure!(
        output.status.success(),
        "cargo metadata: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout)?;
    let mut packages = Vec::new();
    for pkg in metadata["packages"].as_array().unwrap() {
        let native_build = pkg["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["kind"][0] == "custom-build");
        packages.push(json!({
            "name": pkg["name"], "version": pkg["version"], "license":pkg["license"],
            "rust_version": pkg["rust_version"], "links":pkg["links"],"build_script":native_build
        }));
    }
    packages.sort_by_cached_key(|p| format!("{}@{}", p["name"], p["version"]));
    Ok(
        json!({"lock":blake3::hash(&std::fs::read("Cargo.lock")?).to_hex().to_string(),"packages":packages}),
    )
}

/// Reserve an output folder without taking ownership of existing files.
pub fn output_dir(path: &std::path::Path) -> Result<std::path::PathBuf> {
    use std::fs;
    fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))?;
    match fs::create_dir(path) {
        Ok(()) => Ok(path.to_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => {
            Ok(tempfile::Builder::new()
                .prefix("run-")
                .tempdir_in(path)?
                .keep())
        }
        Err(e) => Err(e.into()),
    }
}

#[test]
fn isolated_outputs() {
    let parent = tempfile::tempdir().unwrap();
    let first = output_dir(&parent.path().join("demo")).unwrap();
    std::fs::write(first.join("keep"), "unrelated").unwrap();
    let next = output_dir(&first).unwrap();
    let third = output_dir(&first).unwrap();
    assert!(next.starts_with(&first) && next != first && third != next);
    assert_eq!(
        std::fs::read_to_string(first.join("keep")).unwrap(),
        "unrelated"
    );
}
