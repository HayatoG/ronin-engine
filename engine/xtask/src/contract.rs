//! E00 reads the existing handoff and Cargo resolution. No nested build or tests.
use anyhow::{Context, Result, ensure};
use ronin_forge_bridge::ASSET_VERSION;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const HANDOFF: &str = ".ronin/evidence/forge-handoff.json";
const BRIDGE: &str = "ronin-forge-bridge";
const ASSET: &str = "ronin-asset";
const FORGE: &str = "ronin-forge";
const READER: &str = "ronin-asset-io";
const SCHEMA: &str = "schemas/manifest.v1.json";
const CORPUS: &str = "examples/game/checksums.json";

fn engine() -> Result<PathBuf> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()?)
}

fn metadata(root: &Path) -> Result<Value> {
    let result = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--all-features",
            "--format-version",
            "1",
        ])
        .output()?;
    ensure!(
        result.status.success(),
        "E_METADATA: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(serde_json::from_slice(&result.stdout)?)
}

fn graph(meta: &Value, root: &Path, version: &str) -> Result<()> {
    let packages = meta["packages"]
        .as_array()
        .context("E_METADATA: packages")?;
    let members = meta["workspace_members"]
        .as_array()
        .context("E_METADATA: members")?;
    let nodes = meta["resolve"]["nodes"]
        .as_array()
        .context("E_METADATA: graph")?;
    let workspace = Path::new(
        meta["workspace_root"]
            .as_str()
            .context("E_METADATA: root")?,
    );
    ensure!(
        workspace.canonicalize()? == root,
        "E_METADATA: wrong workspace"
    );
    let package = |name: &str| -> Result<&Value> {
        let mut matches = packages.iter().filter(|p| p["name"] == name);
        let p = matches
            .next()
            .with_context(|| format!("E_CONTRACT: missing {name}"))?;
        ensure!(matches.next().is_none(), "E_CONTRACT: duplicate {name}");
        Ok(p)
    };
    let direct = |p: &Value, target: &Value| -> bool {
        nodes
            .iter()
            .find(|n| n["id"] == p["id"])
            .and_then(|n| n["deps"].as_array())
            .is_some_and(|deps| {
                deps.iter().any(|d| {
                    d["pkg"] == target["id"]
                        && d["dep_kinds"]
                            .as_array()
                            .is_some_and(|kinds| kinds.iter().any(|k| k["kind"].is_null()))
                })
            })
    };
    let asset = package(ASSET)?;
    let facade = package(FORGE)?;
    let reader = package(READER)?;
    let bridge = package(BRIDGE)?;
    for (name, p) in [(ASSET, asset), (FORGE, facade), (READER, reader)] {
        let actual = Path::new(
            p["manifest_path"]
                .as_str()
                .context("E_METADATA: manifest")?,
        );
        let expected = root.join("../crates").join(name).join("Cargo.toml");
        ensure!(
            actual.canonicalize()? == expected.canonicalize()?
                && p["source"].is_null()
                && p["version"] == version
                && !members.contains(&p["id"]),
            "E_CONTRACT: unexpected origin or version of {name}"
        );
    }
    ensure!(
        members.contains(&bridge["id"])
            && direct(bridge, facade)
            && direct(bridge, reader)
            && direct(bridge, asset)
            && direct(facade, asset)
            && direct(reader, asset),
        "E_CONTRACT: missing shared Forge dependencies"
    );
    // Cargo's dependency.name is the upstream package even for renamed imports.
    // Inspect all dependency kinds, including optional, dev and target-specific.
    for id in members {
        let p = packages
            .iter()
            .find(|p| &p["id"] == id)
            .context("E_METADATA: missing member")?;
        if p["name"] != BRIDGE {
            ensure!(
                !direct(p, facade)
                    && !p["dependencies"]
                        .as_array()
                        .context("E_METADATA: dependencies")?
                        .iter()
                        .any(|d| d["name"] == FORGE),
                "E_BOUNDARY: {} imports {FORGE} directly",
                p["name"]
            );
        }
    }
    Ok(())
}

fn read(root: &Path, path: &str) -> Result<Value> {
    let data = fs::read(root.join(path)).with_context(|| format!("E_HANDOFF: missing {path}"))?;
    serde_json::from_slice(&data).with_context(|| format!("E_HANDOFF: invalid {path}"))
}

fn digest(root: &Path, path: &str) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    let mut src =
        fs::File::open(root.join(path)).with_context(|| format!("E_HANDOFF: missing {path}"))?;
    std::io::copy(&mut src, &mut hash)?;
    Ok(hash.finalize().to_hex().to_string())
}

fn matches_hash(root: &Path, path: &str, expected: &Value) -> Result<()> {
    ensure!(
        expected == &digest(root, path)?,
        "E_HANDOFF: hash mismatch for {path}"
    );
    Ok(())
}

fn check_handoff(root: &Path, h: &Value) -> Result<()> {
    ensure!(
        h["schema_version"] == 1
            && h["ok"] == true
            && h["milestone"] == "F1-F6"
            && h["error"].is_null(),
        "E_HANDOFF: F1-F6 not approved"
    );
    let f = &h["checks"];
    let package = read(root, ".ronin/evidence/M13/package.json")?;
    ensure!(
        f["F1"]["clean_build"] == true
            && f["F1"]["milestones"] == 14
            && package["ok"] == true
            && package["version"] == f["F1"]["package_version"]
            && package["blake3"] == f["F1"]["blake3"]
            && package["smoke"]["case"] == "T18",
        "E_HANDOFF: missing M13 promotion"
    );
    matches_hash(root, "Cargo.lock", &h["lockfile_hash"])?;
    ensure!(
        f["F2"]["asset_version"] == ASSET_VERSION
            && f["F2"]["native"] == "crates/ronin-asset"
            && f["F2"]["reader"] == "crates/ronin-asset-io"
            && f["F2"]["facade"] == "crates/ronin-forge/src/bake.rs",
        "E_CONTRACT: F2 asset version or source"
    );
    for (entry, path) in [
        (&f["F2"]["schema"], SCHEMA),
        (&f["F4"]["corpus"], CORPUS),
        (&f["F4"]["fixtures"], "fixtures/manifest.json"),
        (&f["F6"]["handoff"], "docs/engine-handoff.md"),
        (&f["F6"]["release"], "docs/release.md"),
        (&f["F6"]["matrix"], "docs/format-matrix.md"),
    ] {
        ensure!(entry["file"] == path, "E_HANDOFF: expected {path}");
        matches_hash(root, path, &entry["blake3"])?;
    }
    let parity = read(root, ".ronin/evidence/M13/consumer/parity.json")?;
    let lock = &f["F3"]["lock_blake3"];
    matches_hash(root, "integrations/consumer-rust/Cargo.lock", lock)?;
    ensure!(
        parity["ok"] == true
            && parity["client_lock_blake3"] == *lock
            && parity["tolerance"] == h["contract"]["position_m"],
        "E_HANDOFF: F3 parity"
    );
    let corpus = read(root, CORPUS)?;
    ensure!(
        corpus["algorithm"] == "blake3"
            && corpus["files"].as_object().is_some_and(|o| o.len() == 12),
        "E_HANDOFF: F4 incomplete inventory"
    );
    for scene in ["chest", "door", "narrow", "hero"] {
        for file in ["model.glb", "model.ronin.json", "report.json"] {
            let rel = format!("{scene}/{file}");
            matches_hash(
                root,
                &format!("examples/game/{rel}"),
                &corpus["files"][&rel],
            )?;
        }
        let manifest = read(root, &format!("examples/game/{scene}/model.ronin.json"))?;
        ensure!(
            manifest["version"] == ASSET_VERSION
                && manifest["blake3"] == corpus["files"][format!("{scene}/model.glb")]
                && manifest["revision"] == parity["scenes"][scene]["revision"],
            "E_HANDOFF: F4 incompatible {scene} revision"
        );
    }
    ensure!(
        f["F5"]["checks"].as_array().is_some_and(|v| v
            .iter()
            .any(|s| s == "t16_mismatched_manifest_and_out_of_range_table_are_atomic")),
        "E_HANDOFF: F5 manifest rejection proof"
    );
    Ok(())
}

pub fn verify() -> Result<Value> {
    let workspace = engine()?;
    let root = workspace.parent().context("E_METADATA: Forge root")?;
    let h = read(root, HANDOFF)?;
    let state = read(root, ".ronin/run.json")?;
    let proof = &state["handoff"];
    ensure!(
        proof["milestone"] == "F1-F6"
            && proof["evidence"] == HANDOFF
            && proof["input_hash"] == h["input_hash"],
        "E_HANDOFF: stale transfer"
    );
    matches_hash(root, HANDOFF, &proof["digest"])?;
    check_handoff(root, &h)?;
    let checks = &h["checks"];
    let version = checks["F1"]["package_version"]
        .as_str()
        .context("E_HANDOFF: package version")?;
    graph(&metadata(&workspace)?, &workspace, version)?;
    Ok(
        json!({"ok":true,"milestone":"F1-F6","source":h["source"],"forge_version":version,
        "asset_version":ASSET_VERSION,"asset_packages":1,"asset_source":"../crates/ronin-asset",
        "facade_importer":BRIDGE,"reader":READER,"handoff_blake3":proof["digest"],
        "lockfile_hash":h["lockfile_hash"],"engine_lockfile_hash":digest(&workspace,"Cargo.lock")?,
        "schema_blake3":checks["F2"]["schema"]["blake3"],"corpus_files":12,
        "corpus_blake3":checks["F4"]["corpus"]["blake3"],"tolerances":h["contract"],
        "blocked_checks":h["blocked_checks"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_asset_or_aliased_facade_outside_bridge() -> Result<()> {
        let dir = engine()?;
        let mut meta = metadata(&dir)?;
        let h = read(dir.parent().unwrap(), HANDOFF)?;
        let version = h["checks"]["F1"]["package_version"].as_str().unwrap();
        graph(&meta, &dir, version)?;
        let list = meta["packages"].as_array_mut().unwrap();
        let duplicate = list.iter().find(|p| p["name"] == ASSET).unwrap().clone();
        list.push(duplicate);
        assert!(graph(&meta, &dir, version).is_err());
        let list = meta["packages"].as_array_mut().unwrap();
        list.pop();
        let xtask = list.iter_mut().find(|p| p["name"] == "xtask").unwrap();
        xtask["dependencies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":FORGE,"rename":"helper","kind":"dev"}));
        assert!(graph(&meta, &dir, version).is_err());
        Ok(())
    }

    #[test]
    fn rejects_stale_or_changed_contract_without_editing_evidence() -> Result<()> {
        let dir = engine()?;
        let root = dir.parent().unwrap();
        let h = read(root, HANDOFF)?;
        check_handoff(root, &h)?;
        for pointer in [
            "/ok",
            "/lockfile_hash",
            "/checks/F2/schema/blake3",
            "/checks/F2/asset_version",
            "/checks/F3/lock_blake3",
            "/checks/F4/corpus/blake3",
            "/checks/F5/checks",
            "/checks/F6/matrix/blake3",
        ] {
            let mut modified = h.clone();
            *modified.pointer_mut(pointer).unwrap() = Value::Null;
            assert!(check_handoff(root, &modified).is_err(), "{pointer}");
        }
        Ok(())
    }
}
