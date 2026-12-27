//! Process-level proof of the selective edit. The client knows no fixture IDs.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

fn executable() -> Result<PathBuf> {
    if let Some(path) = env::var_os("RONIN_FORGE_BIN") {
        return Ok(PathBuf::from(path).canonicalize()?);
    }
    // Cargo reports the actual executable even with a relative CARGO_TARGET_DIR,
    // an explicit cross compilation target or a local build.target-dir setting.
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "-p",
            "ronin-cli",
            "--message-format=json-render-diagnostics",
        ])
        .output()?;
    ensure!(
        build.status.success(),
        "build: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    for line in build
        .stdout
        .split(|&byte| byte == b'\n')
        .filter(|l| !l.is_empty())
    {
        let message: Value = serde_json::from_slice(line)?;
        if message["reason"] == "compiler-artifact"
            && message["target"]["name"] == "ronin-forge"
            && let Some(path) = message["executable"].as_str()
        {
            return Ok(PathBuf::from(path).canonicalize()?);
        }
    }
    anyhow::bail!("Cargo did not report the ronin-forge executable")
}

struct Client {
    bin: PathBuf,
    dir: PathBuf,
}

impl Client {
    fn call(&self, args: &[&str], status: i32) -> Result<Value> {
        let output = Command::new(&self.bin)
            .current_dir(&self.dir)
            .args(args)
            .arg("--json")
            .output()?;
        let result: Value = serde_json::from_slice(&output.stdout)
            .with_context(|| format!("{args:?}: expected JSON, got {output:?}"))?;
        ensure!(
            output.status.code() == Some(status) && result["ok"] == (status == 0),
            "{args:?}: {result}"
        );
        Ok(result)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        let path = self.dir.join(name);
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("no parent")?)?;
        tmp.write_all(bytes)?;
        tmp.persist_noclobber(path)?;
        Ok(())
    }

    fn save(&self, name: &str, report: &Value) -> Result<()> {
        self.write(name, &serde_json::to_vec_pretty(report)?)
    }

    fn rejected(&self, label: &str, bytes: &[u8], target: &str, code: &str) -> Result<Value> {
        let dir = self.dir.join("negative").join(label);
        fs::create_dir(&dir)?;
        let case = Client {
            bin: self.bin.clone(),
            dir,
        };
        case.write("input.glb", bytes)?;
        let doc = case.call(&["import", "input.glb", "--out", "source.forge.json"], 0)?;
        let file = case.dir.join("source.forge.json");
        let before = fs::read(&file)?;
        case.save("edit.json", &batch(&doc, target)?)?;
        let error = case.call(&["apply", "source.forge.json", "--batch", "edit.json"], 3)?;
        ensure!(error["code"] == code, "unexpected rejection: {error}");
        ensure!(
            fs::read(file)? == before && fs::read(case.dir.join("input.glb"))? == bytes,
            "rejected edit changed {label}"
        );
        Ok(error)
    }
}

fn batch(info: &Value, target: &str) -> Result<Value> {
    let rev = info["revision"].as_str().context("missing revision")?;
    Ok(
        json!({"schema_version":1,"policy":"strict","expected_revision":rev,
        "operations":[{"op":"node.scale_local","target":target,"factor":[1.15,1.15,1.15],
                       "pivot":"local_origin","scope":"instance"}]}),
    )
}

fn node<'a>(info: &'a Value, name: &str) -> Result<&'a Value> {
    let mut found = info["nodes"]
        .as_array()
        .context("missing nodes")?
        .iter()
        .filter(|n| n["name"] == name);
    let item = found.next().with_context(|| format!("missing {name}"))?;
    ensure!(found.next().is_none(), "ambiguous {name}");
    Ok(item)
}

// Change one digit in the fixture's spare translation without changing chunk
// sizes or perturbing the edited node. Confirm it is still a well-formed asset.
fn move_spare(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    let marker = b"\"translation\":[0.8,1.7,0]";
    let pos = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .context("missing Spare translation")?;
    bytes[pos + b"\"translation\":[0.".len()] = b'9';
    let parsed = ronin_forge::SourceAsset::parse(bytes.as_slice())?;
    let spare = node(parsed.json(), "Spare")?;
    ensure!(spare["translation"][0] == 0.9, "Spare mutation failed");
    Ok(bytes)
}

pub fn demo(out: &Path) -> Result<()> {
    let client = Client {
        bin: executable()?,
        dir: xtask::output_dir(out)?,
    };
    let fixtures = ronin_fixtures::generate()?;
    let hero = &fixtures["hero.glb"];
    client.write("before.glb", hero)?;
    let project = "hero.forge.json";
    let imported = client.call(&["import", "before.glb", "--out", project], 0)?;
    let info = client.call(&["inspect", project], 0)?;
    ensure!(
        info["revision"] == imported["revision"],
        "unexpected revision"
    );
    let helmet = node(&info, "Helmet")?;
    let helmet_id = helmet["id"].as_str().context("missing Helmet ID")?;
    let body_id = node(&info, "Body")?["id"]
        .as_str()
        .context("missing Body ID")?;
    ensure!(helmet["eligible"] == true, "Helmet is not editable");
    let batch = batch(&info, helmet_id)?;
    client.save("edit.json", &batch)?;
    let plan = client.call(&["plan", project, "--batch", "edit.json"], 0)?;
    let applied = client.call(&["apply", project, "--batch", "edit.json"], 0)?;
    let changed = format!(
        "/nodes/{}/scale",
        helmet["index"].as_u64().context("missing index")?
    );
    ensure!(
        applied["changed"] == json!([changed])
            && plan["changed"] == applied["changed"]
            && applied["revision_before"] == info["revision"]
            && applied["revision"] != info["revision"],
        "unexpected edit scope or revision: {applied}"
    );
    client.save("diff.json", &applied)?;
    let exported = client.call(
        &[
            "export",
            project,
            "--policy",
            "strict",
            "--out",
            "after.glb",
        ],
        0,
    )?;
    client.save("export.json", &exported)?;
    let verify = client.call(
        &["verify", "before.glb", "after.glb", "--batch", "edit.json"],
        0,
    )?;
    client.save("verify.json", &verify)?;
    ronin_forge::preview::compare_poses(
        &client.dir.join("before.glb"),
        &client.dir.join("after.glb"),
        &client.dir.join("comparison.png"),
    )?;
    let after = fs::read(client.dir.join("after.glb"))?;
    ensure!(
        ronin_forge::hash(&after) == applied["hash"],
        "staged and exported assets disagree"
    );

    let validation = Command::new("node")
        .arg("tools/validator/validate.cjs")
        .arg(client.dir.join("before.glb"))
        .arg(client.dir.join("after.glb"))
        .output()?;
    let report: Value = serde_json::from_slice(&validation.stdout)
        .with_context(|| format!("Khronos: {}", String::from_utf8_lossy(&validation.stderr)))?;
    client.save("validator.json", &report)?;
    ensure!(
        validation.status.success()
            && report["reports"]
                .as_array()
                .is_some_and(|items| items.len() == 2
                    && items
                        .iter()
                        .all(|r| r["numErrors"] == 0 && r["numWarnings"] == 0)),
        "Khronos validation failed: {report}"
    );

    fs::create_dir(client.dir.join("negative"))?;
    let body = client.rejected("body", hero, body_id, "E_SKINNED_EDIT_UNSUPPORTED")?;
    let merged = client.rejected(
        "merged",
        &fixtures["helmet-merged.glb"],
        "Helmet",
        "E_SELECTION_REQUIRES_REGION",
    )?;
    let bad = "negative/tampered.glb";
    client.write(bad, &move_spare(after.clone())?)?;
    let tampered = client.call(&["verify", "before.glb", bad, "--batch", "edit.json"], 4)?;
    ensure!(
        fs::read(client.dir.join("before.glb"))? == *hero
            && fs::read(client.dir.join("after.glb"))? == after,
        "negative control changed published files"
    );
    client.save(
        "negative.json",
        &json!({"ok":true,"body":body,"merged":merged,"tampered":tampered}),
    )?;
    println!(
        "{}",
        json!({"ok":true,"directory":client.dir,"revision":applied["revision"],
                         "changed":applied["changed"],"hash":applied["hash"]})
    );
    Ok(())
}

#[test]
fn mutation_only_translates_spare() -> Result<()> {
    let corpus = ronin_fixtures::generate()?;
    let before = &corpus["hero.glb"];
    let after = move_spare(before.clone())?;
    assert_eq!(before.len(), after.len());
    assert_eq!(
        before
            .iter()
            .zip(after.iter())
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    Ok(())
}
