//! Check normal edges even when only building the simulation without a player.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{path::Path, process::Command};

const CORE: &[&str] = &["ronin-core", "ronin-world", "ronin-assets", "ronin-sim"];
const RUNTIME: &[&str] = &["ronin-asset", "ronin-asset-io"];

fn check(metadata: &Value) -> Result<()> {
    let root = Path::new(
        metadata["workspace_root"]
            .as_str()
            .context("workspace root")?,
    );
    let packages = metadata["packages"].as_array().context("packages")?;
    for name in CORE {
        let package = packages
            .iter()
            .find(|p| p["name"] == *name)
            .context("missing core crate")?;
        for dep in package["dependencies"].as_array().context("dependencies")? {
            if dep["kind"] == "dev" {
                continue;
            }
            let Some(path) = dep["path"].as_str() else {
                continue;
            };
            let target = dep["name"].as_str().context("dependency name")?;
            let parent = if RUNTIME.contains(&target) {
                root.parent().context("missing Forge workspace")?
            } else {
                ensure!(CORE.contains(&target), "E_LAYER: {name} -> {target}");
                root
            };
            ensure!(
                Path::new(path) == parent.join("crates").join(target),
                "E_LAYER: {name} -> {path}"
            );
        }
    }
    Ok(())
}

#[test]
fn normal_edges_stay_in_the_core() -> Result<()> {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--format-version=1",
            "--no-deps",
        ])
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut metadata: Value = serde_json::from_slice(&output.stdout)?;
    check(&metadata)?;
    let sim = metadata["packages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["name"] == "ronin-sim")
        .unwrap();
    sim["dependencies"].as_array_mut().unwrap().push(json!({
        "name":"courtyard", "kind":null, "path":"../../examples/courtyard"
    }));
    assert!(
        check(&metadata)
            .unwrap_err()
            .to_string()
            .contains("ronin-sim -> courtyard")
    );
    Ok(())
}
