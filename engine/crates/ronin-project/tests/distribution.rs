use anyhow::{Context, Result};
use ronin_project::{
    distribution::{open, schema, seal, verify},
    load, load_runtime,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const PROJECT: &str = r#"
[project]
schema_version = 1
id = "test_game"
entry_scene = "scenes/start.scene.json"
[simulation]
tick_hz = 60
seed = 42
[gameplay]
language = "javascript"
entry = "scripts/game.js"
sdk_major = 1
[assets]
manifest = "assets/manifest.json"
"#;
const SCRIPT: &str = "var Ronin = {default: () => ({commands: []})};";
const MODEL: &str = "assets/runtime/chest/model.glb";
const SIDE: &str = "assets/runtime/chest/model.ronin.json";
const GLB: &[u8] = include_bytes!("../../../../examples/game/chest/model.glb");
const JSON: &[u8] = include_bytes!("../../../../examples/game/chest/model.ronin.json");

fn player() -> String {
    format!("ronin-player{}", env::consts::EXE_SUFFIX)
}

fn fixture(parent: &Path) -> Result<PathBuf> {
    let dir = parent.join("Santuário 北 1");
    let root = dir.join("Content");
    for sub in ["assets/runtime/chest", "scenes", "scripts", "input"] {
        fs::create_dir_all(root.join(sub))?;
    }
    fs::write(root.join("ronin.toml"), PROJECT)?;
    fs::write(root.join("scripts/game.js"), SCRIPT)?;
    fs::write(
        root.join("scenes/start.scene.json"),
        br#"{"schema_version":1,"scene_id":"start","entities":[]}"#,
    )?;
    fs::write(root.join(MODEL), GLB)?;
    fs::write(root.join(SIDE), JSON)?;
    let spec = json!({"schema_version":1,"assets":[{
        "id":"chest","source":MODEL,"source_hash":blake3::hash(GLB).to_hex().as_str(),
        "glb":MODEL,"manifest":SIDE,"license":"test","profile":"game-static"
    }]});
    fs::write(
        root.join("assets/manifest.json"),
        serde_json::to_vec(&spec)?,
    )?;
    for file in [
        "LEIA-ME.txt",
        "THIRD_PARTY_NOTICES.txt",
        "LICENCAS.txt",
        "Ubuntu-Font.txt",
    ] {
        fs::write(dir.join(file), file)?;
    }
    fs::write(dir.join(player()), b"dummy player")?;
    Ok(dir)
}

#[test]
fn sealed_install_is_relocatable_and_dev_rejects_raw_js() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let original = fixture(tmp.path())?;
    let manifest = seal(&original, "test_game", "1.0.0")?;
    let dir = tmp.path().join("Copiado · 二");
    fs::rename(&original, &dir)?;
    let root = dir.join("Content");
    let (found, project) = open(&dir)?;
    assert_eq!(found, manifest);
    assert_eq!(found["files"].as_array().unwrap().len(), 11);
    assert_eq!(found["engine_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(schema()["additionalProperties"], false);
    assert_eq!(project.program.as_ref().unwrap().js, SCRIPT);
    assert!(project.program.as_ref().unwrap().map.is_empty());
    assert!(project.assets.contains_key("chest"));
    assert!(
        load(&root)
            .unwrap_err()
            .to_string()
            .starts_with("E_LANGUAGE")
    );
    fs::write(dir.join(".DS_Store"), "finder")?;
    fs::write(root.join("input/.DS_Store"), "finder")?;
    assert_eq!(verify(&dir)?, manifest);
    assert_eq!(seal(&dir, "test_game", "1.0.0")?, manifest);
    seal(&dir, "test_game", "1.0.1")?;
    assert_eq!(open(&dir)?.1.revision, project.revision);
    assert!(seal(&dir, "other", "1").is_err());
    let config = root.join("ronin.toml");
    fs::write(&config, PROJECT.replace("game.js", "unknown.js"))?;
    assert!(
        load_runtime(&root)
            .unwrap_err()
            .to_string()
            .starts_with("E_ENTRY")
    );
    fs::write(config, PROJECT)?;
    let inventory = root.join("assets/manifest.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&inventory)?)?;
    data["assets"][0]["source_hash"] = json!("0".repeat(64));
    fs::write(&inventory, serde_json::to_vec(&data)?)?;
    assert!(
        load_runtime(&root)
            .unwrap_err()
            .to_string()
            .starts_with("E_INTEGRITY")
    );
    Ok(())
}

#[test]
fn missing_and_tampered_files_are_distinct_and_complete() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = fixture(tmp.path())?;
    let report = seal(&dir, "test_game", "1.0.0")?;
    for item in report["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["path"].as_str().unwrap())
        .chain(["manifest.json", "checksums.blake3"])
    {
        let path = dir.join(item);
        let data = fs::read(&path)?;
        fs::write(&path, "damaged")?;
        let err = verify(&dir).unwrap_err();
        assert!(
            err.to_string().starts_with("E_PACKAGE_INTEGRITY"),
            "{item} {err}"
        );
        fs::remove_file(&path)?;
        let err = verify(&dir).unwrap_err();
        assert!(
            err.to_string().starts_with("E_PACKAGE_MISSING"),
            "{item} {err}"
        );
        fs::write(path, data)?;
    }
    fs::write(dir.join("Content/scripts/game.js.map"), "private map")?;
    assert!(verify(&dir).is_err());
    assert!(seal(&dir, "test_game", "1.0.0").is_err());
    Ok(())
}

#[test]
fn resealed_invalid_inventory_cannot_redirect_verification() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = fixture(tmp.path())?;
    let report = seal(&dir, "test_game", "1")?;
    for (field, value) in [
        ("/files/0/path", json!("../outside")),
        ("/files/0/path", json!("/absolute")),
        ("/files/0/path", json!(r"C:\windows")),
        ("/files/0/path", report["files"][1]["path"].clone()),
        ("/schema_version", json!(2)),
        ("/arch", json!("other")),
        ("/project_id", json!("unrelated")),
    ] {
        let mut corrupt = report.clone();
        *corrupt.pointer_mut(field).unwrap() = value;
        let bytes = serde_json::to_vec(&corrupt)?;
        fs::write(dir.join("manifest.json"), &bytes)?;
        fs::write(
            dir.join("checksums.blake3"),
            format!("{}  manifest.json\n", blake3::hash(&bytes)),
        )?;
        assert!(verify(&dir).is_err(), "{field}");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_are_rejected_even_if_content_matches() -> Result<()> {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir()?;
    let dir = fixture(tmp.path())?;
    seal(&dir, "test_game", "1")?;
    let link = tmp.path().join("alias");
    symlink(&dir, &link)?;
    assert!(verify(&link).is_err());
    let outside = tmp.path().join("protected");
    fs::write(&outside, "test")?;
    fs::hard_link(&outside, dir.join("Content/.DS_Store"))?;
    assert!(verify(&dir).is_err());
    fs::remove_file(dir.join("Content/.DS_Store"))?;
    for file in ["Content/scripts", "manifest.json", "checksums.blake3"] {
        let path = dir.join(file);
        let saved = tmp.path().join("saved");
        fs::rename(&path, &saved)?;
        symlink(&saved, &path)?;
        assert!(verify(&dir).is_err());
        assert!(seal(&dir, "test_game", "2").is_err());
        fs::remove_file(&path)?;
        fs::rename(&saved, &path)?;
    }
    Ok(())
}

#[test]
#[ignore = "first build ronin-player in the matching profile"]
fn standalone_clean_home_save_survives_a_compatible_update() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = fixture(temp.path())?;
    let home = temp.path().join("Usuário novo");
    fs::create_dir(&home)?;
    let exe = dir.join(player());
    let original = env::current_exe()?
        .parent()
        .and_then(Path::parent)
        .context("test target")?
        .join(player());
    fs::copy(original, &exe)?;
    let run = |args: &[&str], ok: bool| -> Result<Value> {
        let output = Command::new(&exe)
            .current_dir(&home)
            .env_clear()
            .env("PATH", "")
            .env("HOME", &home)
            .env("LOCALAPPDATA", &home)
            .args(["--headless", "--json"])
            .args(args)
            .output()?;
        let data: Value = serde_json::from_slice(&output.stdout)
            .with_context(|| String::from_utf8_lossy(&output.stderr).into_owned())?;
        assert_eq!(output.status.success(), ok, "{data}");
        Ok(data)
    };
    seal(&dir, "test_game", "1.0.0")?;
    let initial = run(&["--frames", "3", "--save-at", "2"], true)?;
    assert_eq!(initial["package"]["verified"], true);
    assert!(fs::read_dir(&home)?.next().is_some());
    let forbidden = dir.join("Content/save.json");
    assert!(
        run(
            &[
                "--frames",
                "1",
                "--save-at",
                "1",
                "--save",
                forbidden.to_str().unwrap()
            ],
            false
        )?["error"]
            .as_str()
            .unwrap()
            .contains("E_PATH")
    );
    assert!(!forbidden.exists());
    verify(&dir)?;
    seal(&dir, "test_game", "1.0.1")?;
    let updated = run(&["--frames", "3", "--load"], true)?;
    assert_eq!(updated["package"]["game_version"], "1.0.1");
    assert_eq!(updated["game"], initial["game"]);
    fs::write(dir.join("manifest.json"), b"{}")?;
    assert!(
        run(&["--root", "."], false)?["error"]
            .as_str()
            .unwrap()
            .starts_with("E_PACKAGE_INTEGRITY")
    );
    fs::remove_file(dir.join("manifest.json"))?;
    fs::remove_file(dir.join("checksums.blake3"))?;
    assert!(
        run(&[], false)?["error"]
            .as_str()
            .unwrap()
            .starts_with("E_PACKAGE_MISSING")
    );
    Ok(())
}
