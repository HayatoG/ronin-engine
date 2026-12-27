use crate::desktop::binary;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn ronin(root: &Path, args: &[&str]) -> Result<Value> {
    let out = Command::new(binary("ronin").canonicalize()?)
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()?;
    let v: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("{args:?} {}", String::from_utf8_lossy(&out.stderr)))?;
    ensure!(
        out.status.success() && v["ok"] == true,
        "E_GUIDE: {args:?} {v}"
    );
    Ok(v)
}

pub fn guide() -> Result<Value> {
    crate::cargo::run(&[
        "build",
        "--locked",
        "--offline",
        "-p",
        "ronin-cli",
        "-p",
        "ronin-player",
    ])?;
    let dir = tempfile::tempdir()?;
    let work = dir.path();
    ronin(work, &["capabilities"])?;
    let first = ronin(work, &["new", "prototype", "--template", "third-person"])?;
    let root = work.join("prototype");
    let baseline = ronin(&root, &["test", "--scenario", "walk"])?;
    ensure!(
        root.join("AGENTS.md").is_file()
            && baseline["result"]["final"]["flags"]["victory"] == false,
        "E_TEMPLATE"
    );
    let mut snippets = include_str!("../../docs/making-games.md")
        .split("```json")
        .skip(1)
        .map(|x| x.split("```").next().unwrap());
    let edit = snippets
        .next()
        .context("E_GUIDE: missing batch")?
        .replace("REV", first["revision"].as_str().unwrap())
        .replace("\"ID\"", "\"prototype\"");
    fs::write(root.join("edit.json"), edit)?;
    let plan = ronin(&root, &["plan", "--batch", "edit.json"])?;
    let applied = ronin(&root, &["apply", "--batch", "edit.json"])?;
    ensure!(plan["changed"] == applied["changed"], "E_GUIDE: marker");
    fs::write(
        root.join("tests/walk_to_sign.json"),
        snippets.next().context("E_GUIDE: scenario")?,
    )?;
    let walk = ronin(&root, &["test", "--scenario", "walk_to_sign"])?;
    ensure!(
        walk["result"]["final"]["target"] == "south",
        "E_GUIDE: wrong target"
    );
    ronin(work, &["example", "copy", "shrine", "--out", "shrine"])?;
    let shrine = work.join("shrine");
    ronin(&shrine, &["check"])?;
    ronin(
        &shrine,
        &[
            "inspect",
            "--scene",
            "courtyard",
            "--entity",
            "reward_chest",
        ],
    )?;
    ronin(&shrine, &["test", "--scenario", "locked_gate"])?;
    let full = ronin(
        &shrine,
        &[
            "simulate",
            "--scenario",
            "complete_run",
            "--seed",
            "48291",
            "--headless",
        ],
    )?;
    let forge = ronin(&shrine, &["forge", "inspect", "--asset", "gate_frame"])?;
    Ok(
        json!({"ok":true,"shrine":full["result"]["final"]["digest"],"gate":forge["result"]["asset_revision"],
     "template":first["revision"],"edited":applied["revision"],"focused":walk["result"]["final"]["target"]}),
    )
}
