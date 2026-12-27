//! T01 exercises complete processes. No in-memory session survives an invocation.
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn invoke(cwd: &Path, action: &str, input: &Path, target: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ronin-forge"));
    command.current_dir(cwd).arg(action).arg(input);
    if action == "export" {
        command.args(["--policy", "exact"]);
    }
    command
        .arg("--out")
        .arg(target)
        .arg("--json")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn check(out: Output, expected: i32) -> Result<()> {
    let response: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("missing JSON response: {out:?}"))?;
    assert_eq!(out.status.code(), Some(expected), "{response}");
    assert_eq!(response["ok"], expected == 0, "{response}");
    if expected != 0 {
        assert!(
            response["diagnostics"]
                .as_array()
                .is_some_and(|list| !list.is_empty()),
            "{response}"
        );
    }
    Ok(())
}

fn import(root: &Path, bytes: &[u8]) -> Result<(PathBuf, Value)> {
    fs::create_dir_all(root)?;
    let input = root.join("fonte.glb");
    fs::write(&input, bytes)?;
    let project = root.join("projeto");
    fs::create_dir(&project)?;
    let path = project.join("herói.forge.json");
    check(invoke(root, "import", &input, &path).output()?, 0)?;
    assert_eq!(fs::read(&input)?, bytes);
    let doc: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(doc["source_hash"], blake3::hash(bytes).to_string());
    assert!(doc["revision"].as_str().is_some_and(|s| !s.is_empty()));
    let stored = Path::new(doc["source_path"].as_str().context("missing source_path")?);
    assert!(stored.is_relative());
    let stored = project.join(stored).canonicalize()?;
    assert!(stored.starts_with(project.canonicalize()?));
    assert_eq!(fs::read(stored)?, bytes);
    Ok((path, doc))
}

#[test]
fn t01_exact_even_after_relocation_and_loss_of_original_input() -> Result<()> {
    let cases = ronin_fixtures::generate()?;
    for name in ["hero.glb", "unknown-extension.glb"] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let bytes = &cases[name];
        let (path, doc) = import(root, bytes)?;
        let (_, copy) = import(&root.join("second"), bytes)?;
        assert_eq!(copy["revision"], doc["revision"]);
        fs::remove_file(root.join("fonte.glb"))?;
        let moved = root.join("Baú e espada 刀");
        fs::rename(path.parent().unwrap(), &moved)?;
        let cwd = root.join("another directory");
        fs::create_dir(&cwd)?;
        let exported = root.join("saída.glb");
        let new_path = moved.join(path.file_name().unwrap());
        let saved = fs::read(&new_path)?;
        check(invoke(&cwd, "export", &new_path, &exported).output()?, 0)?;
        assert_eq!(&fs::read(exported)?, bytes);
        assert_eq!(fs::read(new_path)?, saved);
    }
    Ok(())
}

#[test]
fn missing_corrupt_or_future_source_never_publishes() -> Result<()> {
    let cases = ronin_fixtures::generate()?;
    let bytes = &cases["hero.glb"];
    for failure in ["future", "corrupt", "lost"] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let (path, mut doc) = import(root, bytes)?;
        let stored = path
            .parent()
            .unwrap()
            .join(doc["source_path"].as_str().unwrap());
        match failure {
            "future" => {
                doc["schema_version"] = json!(999);
                fs::write(&path, serde_json::to_vec(&doc)?)?;
            }
            // Use a *valid* GLB from a different source. Syntax checks alone cannot catch it.
            "corrupt" => fs::write(stored, &cases["duplicate-names.glb"])?,
            _ => fs::remove_file(stored)?,
        }
        let before = fs::read(&path)?;
        let target = root.join("forbidden.glb");
        let output = invoke(root, "export", &path, &target).output()?;
        let status = output
            .status
            .code()
            .context("process terminated unexpectedly")?;
        assert!(matches!(status, 2 | 3 | 4 | 6), "{failure}: {output:?}");
        check(output, status)?;
        assert!(!target.try_exists()?);
        assert_eq!(fs::read(&path)?, before);
        assert_eq!(&fs::read(root.join("fonte.glb"))?, bytes);
    }
    Ok(())
}

#[test]
fn exact_never_replaces_an_existing_destination() -> Result<()> {
    let cases = ronin_fixtures::generate()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let (path, _) = import(root, &cases["hero.glb"])?;
    let occupied = root.join("occupied.glb");
    fs::write(&occupied, b"unrelated data")?;
    for target in [occupied, root.join("fonte.glb")] {
        let before = fs::read(&target)?;
        check(invoke(root, "export", &path, &target).output()?, 5)?;
        assert_eq!(fs::read(&target)?, before);
    }
    Ok(())
}

#[test]
fn concurrent_export_has_one_winner_and_preserves_winning_bytes() -> Result<()> {
    let cases = ronin_fixtures::generate()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let target = root.join("shared.glb");
    let mut children = Vec::new();
    let mut projects = Vec::new();
    for name in ["hero.glb", "duplicate-names.glb"] {
        let (path, _) = import(&root.join(name), &cases[name])?;
        projects.push((path, name));
    }
    for (path, name) in projects {
        children.push((invoke(root, "export", &path, &target).spawn()?, name));
    }
    let mut winners = Vec::new();
    for (child, name) in children {
        let output = child.wait_with_output()?;
        if output.status.success() {
            check(output, 0)?;
            winners.push(name);
        } else {
            check(output, 5)?;
        }
    }
    assert_eq!(winners.len(), 1);
    assert_eq!(fs::read(target)?, cases[winners[0]]);
    Ok(())
}
