//! Checked-in reference packages are also inputs to isolated consumers. Build
//! from scratch into a new directory and compare before invoking Khronos.
use anyhow::{Result, ensure};
use ronin_forge::bake::{BakeProfile, publish};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn reference(dir: &Path, hero: &Path) -> Result<Vec<PathBuf>> {
    let mut checks = serde_json::Map::new();
    let mut models = vec![];
    for (name, path, profile) in [
        (
            "chest",
            Path::new("examples/chest/chest.forge.json"),
            "game-static",
        ),
        (
            "door",
            Path::new("examples/door/door.forge.json"),
            "game-static",
        ),
        (
            "narrow",
            Path::new("examples/door/narrow.forge.json"),
            "game-static",
        ),
        ("hero", hero, "game-character"),
    ] {
        let out = dir.join(name);
        let info = publish(path, &BakeProfile::named(profile)?, &out)?;
        if matches!(name, "door" | "narrow") {
            ensure!(
                info["metrics"]["corridor"]["passes"] == (name == "door"),
                "T14 {name}: {info}"
            );
        }
        models.push(out.join("model.glb"));
        for f in ["model.glb", "model.ronin.json", "report.json"] {
            checks.insert(
                format!("{name}/{f}"),
                json!(ronin_forge::hash(&fs::read(out.join(f))?)),
            );
        }
    }
    let inventory = json!({"algorithm":"blake3","files":checks,"attribution":"Original Ronin analytic fixtures and procedural recipes. Source in crates/ronin-fixtures, examples/chest and examples/door."});
    ronin_forge::storage::publish(
        &dir.join("checksums.json"),
        &serde_json::to_vec_pretty(&inventory)?,
        false,
    )?;
    Ok(models)
}

pub fn create(out: &Path) -> Result<()> {
    let dir = xtask::output_dir(out)?;
    let temp = tempfile::tempdir()?;
    crate::fixtures::create(temp.path())?;
    let models = reference(&dir, &temp.path().join("hero.glb"))?;
    println!("{}", json!({"ok":true,"directory":dir,"models":models}));
    Ok(())
}
pub fn verify(dir: &Path) -> Result<Vec<PathBuf>> {
    let out = dir.join("game");
    let models = reference(&out, &dir.join("hero.glb"))?;
    let checked = Path::new("examples/game");
    let inventory: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("checksums.json"))?)?;
    for path in inventory["files"].as_object().unwrap().keys() {
        ensure!(
            fs::read(out.join(path))? == fs::read(checked.join(path))?,
            "outdated reference {path}"
        );
    }
    ensure!(
        fs::read(out.join("checksums.json"))? == fs::read(checked.join("checksums.json"))?,
        "outdated checksums"
    );
    Ok(models)
}
