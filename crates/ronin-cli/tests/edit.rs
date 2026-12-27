//! End-to-end transactions over the published CLI. Each read opens a new process.
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PROJECT: &str = "herói.forge.json";

fn command(dir: &Path, action: &str, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ronin-forge"));
    cmd.current_dir(dir)
        .arg(action)
        .args(args)
        .arg("--json")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn check(out: Output, status: i32) -> Result<Value> {
    let response: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("expected one JSON response: {out:?}"))?;
    assert_eq!(out.status.code(), Some(status), "{response}");
    assert_eq!(response["ok"], status == 0, "{response}");
    if status != 0 {
        assert!(
            response["diagnostics"]
                .as_array()
                .is_some_and(|d| !d.is_empty()),
            "{response}"
        );
    }
    Ok(response)
}

fn import(name: &str) -> Result<TempDir> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join(name), &ronin_fixtures::generate()?[name])?;
    check(
        command(dir.path(), "import", &[name, "--out", PROJECT]).output()?,
        0,
    )?;
    Ok(dir)
}

fn revision(dir: &Path) -> Result<String> {
    let doc: Value = serde_json::from_slice(&fs::read(dir.join(PROJECT))?)?;
    Ok(doc["revision"]
        .as_str()
        .context("missing revision")?
        .to_owned())
}

fn inspect(dir: &Path) -> Result<Vec<Value>> {
    let response = check(command(dir, "inspect", &[PROJECT]).output()?, 0)?;
    Ok(response["nodes"]
        .as_array()
        .context("missing nodes")?
        .clone())
}

fn node<'a>(nodes: &'a [Value], name: &str) -> &'a Value {
    let matches = nodes
        .iter()
        .filter(|v| v["name"] == name)
        .collect::<Vec<_>>();
    assert_eq!(matches.len(), 1, "expected a unique node named {name}");
    matches[0]
}

fn edit(target: &str, factor: f64) -> Value {
    json!({"op":"node.scale_local","target":target,"factor":[factor,factor,factor],
           "pivot":"local_origin","scope":"instance"})
}

fn batch(dir: &Path, name: &str, operations: &[Value]) -> Result<()> {
    let batch = json!({"schema_version":1,"expected_revision":revision(dir)?,
                  "policy":"strict","operations":operations});
    fs::write(dir.join(name), serde_json::to_vec(&batch)?)?;
    Ok(())
}

fn check_pose(dir: &Path, helmet_id: &str, expected: f64) -> Result<()> {
    let nodes = inspect(dir)?;
    assert_eq!(node(&nodes, "Helmet")["id"], helmet_id);
    for (name, scale) in [("Helmet", expected), ("Spare", 1.), ("Body", 1.)] {
        let values = node(&nodes, name)["scale"]
            .as_array()
            .context("missing scale")?;
        assert_eq!(values.len(), 3);
        for value in values {
            assert!(
                (value.as_f64().unwrap() - scale).abs() <= 1e-5,
                "{name}: {values:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn plan_apply_undo_redo_and_stale_batch_survive_reopening() -> Result<()> {
    let temp = import("hero.glb")?;
    let dir = temp.path();
    let before = fs::read(dir.join(PROJECT))?;
    let original = revision(dir)?;
    let nodes = inspect(dir)?;
    let helmet_id = node(&nodes, "Helmet")["id"].as_str().unwrap();
    batch(dir, "edit.json", &[edit(helmet_id, 1.15)])?;
    let args = [PROJECT, "--batch", "edit.json"];
    check(command(dir, "plan", &args).output()?, 0)?;
    assert_eq!(fs::read(dir.join(PROJECT))?, before);
    check_pose(dir, helmet_id, 1.)?;

    check(command(dir, "apply", &args).output()?, 0)?;
    let applied = revision(dir)?;
    assert_ne!(applied, original);
    check_pose(dir, helmet_id, 1.15)?;

    check(
        command(dir, "undo", &[PROJECT, "--expected-revision", &applied]).output()?,
        0,
    )?;
    let undone = revision(dir)?;
    assert_ne!(undone, applied);
    assert_ne!(undone, original);
    check_pose(dir, helmet_id, 1.)?;
    let saved = fs::read(dir.join(PROJECT))?;
    let response = check(command(dir, "apply", &args).output()?, 5)?;
    assert!(response.to_string().contains("E_REVISION_CONFLICT"));
    assert_eq!(fs::read(dir.join(PROJECT))?, saved);

    check(
        command(dir, "redo", &[PROJECT, "--expected-revision", &undone]).output()?,
        0,
    )?;
    let redone = revision(dir)?;
    assert!(![original, applied, undone].contains(&redone));
    check_pose(dir, helmet_id, 1.15)?;
    assert_eq!(
        fs::read(dir.join("hero.glb"))?,
        ronin_fixtures::generate()?["hero.glb"]
    );
    Ok(())
}

#[test]
fn t04_ambiguous_name_reports_both_candidates_without_writing() -> Result<()> {
    let temp = import("duplicate-names.glb")?;
    let dir = temp.path();
    let saved = fs::read(dir.join(PROJECT))?;
    let nodes = inspect(dir)?;
    let candidates = nodes
        .iter()
        .filter(|n| n["name"] == "Helmet")
        .map(|n| n["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(candidates.len(), 2);
    assert_ne!(candidates[0], candidates[1]);
    batch(dir, "edit.json", &[edit("Helmet", 1.15)])?;
    for action in ["plan", "apply"] {
        let response = check(
            command(dir, action, &[PROJECT, "--batch", "edit.json"]).output()?,
            3,
        )?;
        let report = response.to_string();
        assert!(report.contains("E_AMBIGUOUS_SELECTION"), "{report}");
        for candidate in &candidates {
            assert!(report.contains(candidate), "{report}");
        }
        assert_eq!(fs::read(dir.join(PROJECT))?, saved);
    }
    Ok(())
}

#[test]
fn t05_concurrent_clients_share_one_expected_revision() -> Result<()> {
    let temp = import("hero.glb")?;
    let dir = temp.path();
    let initial = revision(dir)?;
    let nodes = inspect(dir)?;
    let id = node(&nodes, "Helmet")["id"].as_str().unwrap();
    let requests = [("a.json", 1.15), ("b.json", 1.25)];
    for (name, amount) in requests {
        batch(dir, name, &[edit(id, amount)])?;
    }
    let mut jobs = Vec::new();
    for (name, amount) in requests {
        jobs.push((
            command(dir, "apply", &[PROJECT, "--batch", name]).spawn()?,
            amount,
        ));
    }
    let mut winners = vec![];
    for (child, amount) in jobs {
        let out = child.wait_with_output()?;
        if out.status.success() {
            check(out, 0)?;
            winners.push(amount);
        } else {
            let response = check(out, 5)?;
            assert!(response.to_string().contains("E_REVISION_CONFLICT"));
        }
    }
    assert_eq!(winners.len(), 1);
    assert_ne!(revision(dir)?, initial);
    check_pose(dir, id, winners[0])
}

#[test]
fn t06_skinned_second_operation_rolls_back_the_entire_batch() -> Result<()> {
    let temp = import("hero.glb")?;
    let dir = temp.path();
    let saved = fs::read(dir.join(PROJECT))?;
    let nodes = inspect(dir)?;
    let helmet = node(&nodes, "Helmet")["id"].as_str().unwrap();
    let body = node(&nodes, "Body")["id"].as_str().unwrap();
    batch(dir, "edit.json", &[edit(helmet, 1.15), edit(body, 1.15)])?;
    let response = check(
        command(dir, "apply", &[PROJECT, "--batch", "edit.json"]).output()?,
        3,
    )?;
    assert!(
        response.to_string().contains("E_SKINNED_EDIT_UNSUPPORTED"),
        "{response}"
    );
    assert_eq!(fs::read(dir.join(PROJECT))?, saved);
    check_pose(dir, helmet, 1.)
}
