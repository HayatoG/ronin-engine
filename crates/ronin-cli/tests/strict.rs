use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const PROJECT: &str = "scene.forge.json";

fn invoke(dir: &Path, args: &[&str], status: i32) -> Result<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_ronin-forge"))
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()?;
    let result: Value =
        serde_json::from_slice(&out.stdout).with_context(|| format!("{args:?}: {out:?}"))?;
    assert_eq!(out.status.code(), Some(status), "{result}");
    assert_eq!(result["ok"], status == 0, "{result}");
    Ok(result)
}

fn setup(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let source = ronin_fixtures::generate()?.remove(name).unwrap();
    fs::write(dir.join("before.glb"), &source)?;
    let imported = invoke(dir, &["import", "before.glb", "--out", PROJECT], 0)?;
    let info = invoke(dir, &["inspect", PROJECT], 0)?;
    assert_eq!(info["revision"], imported["revision"]);
    let target = info["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "Helmet");
    let selection = if name == "helmet-merged.glb" {
        assert!(target.is_none());
        "Helmet"
    } else {
        target.unwrap()["id"].as_str().unwrap()
    };
    let batch = json!({"schema_version":1,"expected_revision":info["revision"],"policy":"strict",
        "operations":[{"op":"node.scale_local","target":selection,"factor":[1.15,1.15,1.15],
        "scope":"instance","pivot":"local_origin"}]});
    fs::write(dir.join("edit.json"), serde_json::to_vec(&batch)?)?;
    Ok(source)
}

// Read both chunks independently of the implementation under test.
fn chunks(bytes: &[u8]) -> Result<(Value, &[u8])> {
    assert_eq!(&bytes[..8], b"glTF\x02\0\0\0");
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into()?) as usize,
        bytes.len()
    );
    assert_eq!(&bytes[16..20], b"JSON");
    let end = 20 + u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    assert_eq!(end % 4, 0);
    assert_eq!(&bytes[end + 4..end + 8], b"BIN\0");
    assert_eq!(
        u32::from_le_bytes(bytes[end..end + 4].try_into()?) as usize,
        bytes.len() - end - 8
    );
    Ok((serde_json::from_slice(&bytes[20..end])?, &bytes[end + 8..]))
}

#[test]
fn t02_strict_export_edits_only_one_shared_instance() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let src = setup(dir, "hero.glb")?;
    let edit = invoke(dir, &["apply", PROJECT, "--batch", "edit.json"], 0)?;
    let args = [
        "export",
        PROJECT,
        "--policy",
        "strict",
        "--out",
        "after.glb",
    ];
    invoke(dir, &args, 0)?;
    let output = fs::read(dir.join("after.glb"))?;
    let (mut expected, bin) = chunks(&src)?;
    let (actual, stored) = chunks(&output)?;
    assert_eq!(bin, stored);
    let nodes = expected["nodes"].as_array().unwrap();
    let helmet = nodes.iter().position(|n| n["name"] == "Helmet").unwrap();
    let spare = nodes.iter().position(|n| n["name"] == "Spare").unwrap();
    assert_eq!(nodes[helmet]["mesh"], nodes[spare]["mesh"]);
    assert_eq!(edit["changed"], json!([format!("/nodes/{helmet}/scale")]));
    let scale: [f32; 3] = serde_json::from_value(actual["nodes"][helmet]["scale"].clone())?;
    assert_eq!(scale, [1.15; 3]);
    expected["nodes"][helmet]["scale"] = actual["nodes"][helmet]["scale"].clone();
    assert_eq!(actual, expected);
    invoke(
        dir,
        &["verify", "before.glb", "after.glb", "--batch", "edit.json"],
        0,
    )?;
    invoke(dir, &args, 5)?;
    assert_eq!(fs::read(dir.join("before.glb"))?, src);
    assert_eq!(fs::read(dir.join("after.glb"))?, output);
    Ok(())
}

#[test]
fn t03_merged_helmet_does_not_publish_a_body_edit() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let src = setup(dir, "helmet-merged.glb")?;
    let original = fs::read(dir.join(PROJECT))?;
    for action in ["plan", "apply"] {
        let error = invoke(dir, &[action, PROJECT, "--batch", "edit.json"], 3)?;
        assert_eq!(error["code"], "E_SELECTION_REQUIRES_REGION");
        assert_eq!(error["changed"], json!([]));
        assert_eq!(error["artifacts"], json!([]));
        assert_eq!(fs::read(dir.join(PROJECT))?, original);
        assert_eq!(fs::read(dir.join("before.glb"))?, src);
    }
    invoke(
        dir,
        &[
            "export",
            PROJECT,
            "--policy",
            "exact",
            "--out",
            "recovered.glb",
        ],
        0,
    )?;
    assert_eq!(fs::read(dir.join("recovered.glb"))?, src);
    Ok(())
}
