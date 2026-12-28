use anyhow::Result;
use ronin_project::{load, load_runtime, read_local, schemas};
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};

const CONFIG: &str = r#"
[project]
schema_version = 1
id = "shrine"
entry_scene = "scenes/courtyard.scene.json"
[simulation]
tick_hz = 60
seed = 48291
[gameplay]
language = "rust"
entry = "src/main.rs"
sdk_major = 1
[assets]
manifest = "assets/manifest.json"
"#;
const RULE: &str = "fn main() {}";
const SCENE: &str = r#"{"schema_version":1,"scene_id":"courtyard","entities":[]}"#;
const SOURCE: &[u8] = include_bytes!("../../../../examples/chest/chest.forge.json");
const GLB: &[u8] = include_bytes!("../../../../examples/game/chest/model.glb");
const SIDECAR: &[u8] = include_bytes!("../../../../examples/game/chest/model.ronin.json");

fn setup() -> Result<(TempDir, Value)> {
    let dir = tempdir()?;
    let root = dir.path();
    for path in ["src", "assets/source", "assets/chest", "scenes"] {
        fs::create_dir_all(root.join(path))?;
    }
    fs::write(root.join("ronin.toml"), CONFIG)?;
    fs::write(root.join("src/main.rs"), RULE)?;
    fs::write(root.join("scenes/courtyard.scene.json"), SCENE)?;
    fs::write(root.join("assets/source/chest.forge.json"), SOURCE)?;
    fs::write(root.join("assets/chest/model.glb"), GLB)?;
    fs::write(root.join("assets/chest/model.ronin.json"), SIDECAR)?;
    let data = json!({"schema_version":1,"assets":[{
        "id":"chest_oak","source":"assets/source/chest.forge.json",
        "source_hash":blake3::hash(SOURCE).to_hex().as_str(),
        "profile":"game-static","license":"fixture","glb":"assets/chest/model.glb",
        "manifest":"assets/chest/model.ronin.json"
    }]});
    save(root, &data)?;
    Ok((dir, data))
}

fn save(root: &Path, data: &Value) -> Result<()> {
    fs::write(root.join("assets/manifest.json"), serde_json::to_vec(data)?)?;
    Ok(())
}

#[test]
fn project_uses_real_forge_pair_without_mutating_sources() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    let first = load(root)?;
    assert_eq!(first.id, "shrine");
    assert_eq!(first.scene, "courtyard");
    assert_eq!(first.seed, 48291);
    assert_eq!(first.tick_hz, 60);
    let asset = &first.assets["chest_oak"];
    assert_eq!(asset.asset_id.as_ref(), "chest_oak");
    assert!(asset.bindings.contains_key("lid"));
    assert!(!asset.cpu.buffers.is_empty());
    assert_eq!(first.revision.len(), 64);
    assert_eq!(first.revision, load_runtime(root)?.revision);
    assert_eq!(
        fs::read(root.join("assets/source/chest.forge.json"))?,
        SOURCE
    );

    fs::write(root.join("assets/source/chest.forge.json"), b"changed")?;
    assert!(load(root).unwrap_err().to_string().contains("E_INTEGRITY"));
    fs::remove_file(root.join("assets/source/chest.forge.json"))?;
    assert!(load(root).is_err());
    assert_eq!(first.revision, load_runtime(root)?.revision);
    let mut bad = GLB.to_vec();
    bad[200] ^= 1;
    fs::write(root.join("assets/chest/model.glb"), bad)?;
    assert!(
        load_runtime(root)
            .unwrap_err()
            .to_string()
            .contains("E_INTEGRITY")
    );
    assert!(first.assets["chest_oak"].bindings.contains_key("lid"));
    Ok(())
}

#[test]
fn empty_project_and_typescript_rule_revision() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    save(root, &json!({"schema_version":1,"assets":[]}))?;
    let rust = load(root)?;
    assert!(rust.assets.is_empty());
    fs::write(root.join("src/main.ts"), "export function tick() {}")?;
    fs::write(
        root.join("ronin.toml"),
        CONFIG
            .replace("rust", "typescript")
            .replace("main.rs", "main.ts"),
    )?;
    let ts = load(root)?;
    assert_eq!(ts.language, "typescript");
    assert_ne!(ts.revision, rust.revision);
    fs::write(
        root.join("src/main.ts"),
        "export function tick() {return 1}",
    )?;
    let changed = load(root)?;
    assert_ne!(changed.revision, ts.revision);
    fs::write(
        root.join("scenes/courtyard.scene.json"),
        SCENE.replace("[]", "[{}]"),
    )?;
    assert_ne!(changed.revision, load(root)?.revision);
    fs::write(root.join("src/main.ts"), " ")?;
    assert!(load(root).unwrap_err().to_string().contains("E_ENTRY"));
    Ok(())
}

#[test]
fn inventory_checks_versions_profiles_ids_hashes_and_licenses() -> Result<()> {
    let (dir, data) = setup()?;
    let root = dir.path();
    let mut duplicate = data.clone();
    duplicate["assets"]
        .as_array_mut()
        .unwrap()
        .push(data["assets"][0].clone());
    save(root, &duplicate)?;
    assert!(
        load(root)
            .unwrap_err()
            .to_string()
            .contains("E_DUPLICATE_ID")
    );
    for (key, value, code) in [
        ("profile", "game-character", "E_PROFILE"),
        ("profile", "unknown", "E_PROFILE"),
        ("source_hash", "bad", "E_INTEGRITY"),
        ("license", "  ", "E_LICENSE"),
        ("id", "bad id", "E_ID"),
        ("source", "../hero.glb", "E_PATH"),
        ("glb", "https://example.invalid/model.glb", "E_PATH"),
        ("manifest", "/tmp/model.ronin.json", "E_PATH"),
        ("extra", "unsupported", "E_MANIFEST"),
    ] {
        let mut invalid = data.clone();
        invalid["assets"][0][key] = json!(value);
        save(root, &invalid)?;
        let err = load_runtime(root).unwrap_err();
        assert!(err.to_string().contains(code), "{key}: {err}");
    }
    save(root, &json!({"schema_version":2,"assets":[]}))?;
    assert!(load(root).unwrap_err().to_string().contains("E_VERSION"));
    Ok(())
}

#[test]
fn project_checks_schema_sdk_rule_and_paths() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    for (old, new, code) in [
        ("schema_version = 1", "schema_version = 0", "E_VERSION"),
        ("schema_version = 1", "schema_version = 2", "E_VERSION"),
        ("sdk_major = 1", "sdk_major = 3", "E_SDK"),
        ("shrine", "shrine/child", "E_ID"),
        ("tick_hz = 60", "tick_hz = 0", "E_TICK_HZ"),
        ("rust", "unsupported", "E_LANGUAGE"),
        ("main.rs", "main.ts", "E_ENTRY"),
        ("src/main.rs", "../main.rs", "E_PATH"),
        ("scenes/", "scenes/../scenes/", "E_PATH"),
        ("assets/manifest.json", "C:/manifest.json", "E_PATH"),
        ("[simulation]", "other = 1\n[simulation]", "E_PROJECT"),
    ] {
        fs::write(root.join("ronin.toml"), CONFIG.replace(old, new))?;
        let err = load(root).unwrap_err();
        assert!(err.to_string().contains(code), "{new}: {err}");
    }
    for invalid in [
        r"..\main.rs",
        "./src/main.rs",
        "src//main.rs",
        "src/./main.rs",
        "src",
    ] {
        assert!(read_local(root, invalid, 1024).is_err());
    }
    assert!(
        read_local(root, "src/main.rs", 2)
            .unwrap_err()
            .to_string()
            .contains("E_LIMIT")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlinks_are_rejected_including_intermediate_directories() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (dir, _) = setup()?;
    let root = dir.path();
    symlink("src", root.join("other"))?;
    symlink("src/main.rs", root.join("main.rs"))?;
    for linked in ["other/main.rs", "main.rs"] {
        fs::write(
            root.join("ronin.toml"),
            CONFIG.replace("src/main.rs", linked),
        )?;
        let err = load(root).unwrap_err();
        assert!(err.to_string().contains("E_PATH"), "{err}");
    }
    Ok(())
}

#[test]
fn schemas_are_closed_and_versioned() {
    let docs = schemas();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs["project.v1"]["additionalProperties"], false);
    assert_eq!(docs["assets.v1"]["additionalProperties"], false);
    assert_eq!(
        docs["assets.v1"]["$defs"]["AssetSpec"]["properties"]["source_hash"]["pattern"],
        "^[a-f0-9]{64}$"
    );
    assert_eq!(
        docs["project.v1"]["$defs"]["Gameplay"]["properties"]["sdk_major"]["maximum"],
        2
    );
}

#[test]
fn revision_tracks_prefabs_alternate_scenes_input_and_nested_rule_modules() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    let files = [
        "prefabs/chest.prefab.json",
        "scenes/narrow_gate.scene.json",
        "input/actions.json",
        "src/rules/gate.rs",
        "src/logic/items.ts",
    ];
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, b"original")?;
    }
    let original = load(root)?.revision;
    for file in files {
        fs::write(root.join(file), b"changed")?;
        let changed = load(root)?.revision;
        assert_ne!(original, changed, "{file}");
        assert_eq!(changed, load_runtime(root)?.revision);
        fs::write(root.join(file), b"original")?;
    }
    // The same contents and names yield the same revision across creation
    // orders, project locations and the absence of editable asset sources.
    let (copy, _) = setup()?;
    fs::remove_dir_all(copy.path().join("assets/source"))?;
    for file in files.into_iter().rev() {
        let path = copy.path().join(file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, b"original")?;
    }
    assert_eq!(load_runtime(copy.path())?.revision, original);
    fs::rename(
        root.join("src/rules/gate.rs"),
        root.join("src/rules/door.rs"),
    )?;
    assert_ne!(load(root)?.revision, original);
    Ok(())
}

#[test]
fn document_scan_has_directory_and_byte_limits() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    fs::create_dir_all(root.join("prefabs").join("p/".repeat(16)))?;
    assert!(load(root).unwrap_err().to_string().contains("E_LIMIT"));
    fs::remove_dir_all(root.join("prefabs"))?;
    fs::File::create(root.join("src/oversize.rs"))?.set_len((16 << 20) + 1)?;
    assert!(load(root).unwrap_err().to_string().contains("E_LIMIT"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn optional_directories_and_nested_documents_never_follow_links() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (dir, _) = setup()?;
    let root = dir.path();
    symlink("src", root.join("input"))?;
    assert!(load(root).unwrap_err().to_string().contains("E_PATH"));
    fs::remove_file(root.join("input"))?;
    symlink("../assets", root.join("src/redirect"))?;
    assert!(
        load_runtime(root)
            .unwrap_err()
            .to_string()
            .contains("E_PATH")
    );
    Ok(())
}

#[test]
fn optional_unicode_title_is_bounded_and_part_of_the_revision() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    let original = load(root)?;
    assert_eq!(original.title, None);
    let config = root.join("ronin.toml");
    let write = |label: &str| {
        fs::write(
            &config,
            CONFIG.replace("[project]", &format!("[project]\ntitle = {label}")),
        )
    };
    write("\"Céu de âmbar · 北\"")?;
    let titled = load_runtime(root)?;
    assert_eq!(titled.title.as_deref(), Some("Céu de âmbar · 北"));
    assert_ne!(titled.revision, original.revision);
    for invalid in [
        r#""""#,
        r#""  ""#,
        r#""bad\nname""#,
        &format!("\"{}\"", "á".repeat(65)),
    ] {
        write(invalid)?;
        assert!(load(root).unwrap_err().to_string().contains("E_TITLE"));
    }
    write(&format!("\"{}\"", "á".repeat(64)))?;
    assert_eq!(load(root)?.title.unwrap().chars().count(), 64);
    fs::write(config, CONFIG)?;
    assert_eq!(load(root)?.revision, original.revision);
    Ok(())
}

#[test]
fn presentation_is_optional_closed_and_part_of_the_revision() -> Result<()> {
    let (dir, _) = setup()?;
    let root = dir.path();
    let old = load(root)?;
    assert!(old.presentation.is_none());
    let configure = |body: &str| {
        fs::write(
            root.join("ronin.toml"),
            format!("{CONFIG}\n[presentation]\n{body}\n"),
        )
    };
    configure("")?;
    let empty = load(root)?;
    assert_eq!(empty.presentation.unwrap(), Default::default());
    configure(r#"objectives = [{text="Pontos {count}", count="points"}]"#)?;
    let board = load_runtime(root)?;
    assert_ne!(board.revision, empty.revision);
    assert_eq!(board.revision, load(root)?.revision);
    assert_eq!(
        board.presentation.unwrap().objectives[0].count.as_deref(),
        Some("points")
    );
    for body in [
        r#"theme = "other""#,
        r#"hints = { unknown = "text" }"#,
        r#"messages = { unknown = "text" }"#,
        r#"inventory = [{ text = "X", icon = "missing" }]"#,
        r#"icons = { dot = [{shape="circle", color=[0,0,0,255], radius=0}] }"#,
        r#"icons = { line = [{shape="polygon", color=[0,0,0,255], points=[[0,0],[1,1]]}] }"#,
        r#"prompts = [{ text = "", target = "test" }]"#,
        r#"objectives = [{ text = "X", typo = true }]"#,
    ] {
        configure(body)?;
        assert!(load(root).is_err() && load_runtime(root).is_err(), "{body}");
    }
    fs::write(root.join("ronin.toml"), CONFIG)?;
    assert_eq!(load(root)?.revision, old.revision);
    Ok(())
}
