use super::*;
use ronin_assets::{AssetSource, runtime::RuntimeSource};
use ronin_forge_bridge::source::{HeroSource, RecipeSource};
use std::{collections::BTreeSet, path::Component, process::Command, sync::Barrier, thread};
use tempfile::tempdir;

fn read(root: &Path, path: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(root.join(path))?)?)
}

fn entity<'a>(scene: &'a Value, id: &str) -> Option<&'a Value> {
    scene["entities"]
        .as_array()?
        .iter()
        .find(|item| item["id"] == id)
}

#[test]
fn generic_projects_compile_in_isolation_and_have_no_demo_rules() -> Result<()> {
    let tmp = tempdir()?;
    for name in ["empty", "third-person"] {
        let root = tmp.path().join(format!("Pátio +{name}"));
        create(&root, name)?;
        for sub in [
            "assets/source",
            "assets/runtime",
            "prefabs",
            "scenes",
            "src",
            "input",
            "tests",
            ".ronin",
            "dist",
        ] {
            assert!(root.join(sub).is_dir());
        }
        assert_eq!(
            fs::read_to_string(root.join("RONIN-LICENSES.txt"))?,
            RONIN_LICENSES
        );
        let config = fs::read_to_string(root.join("ronin.toml"))?;
        assert!(config.contains("scenes/main.scene.json"));
        assert!(config.contains("id = \"P_tio__"));
        let assets = read(&root, "assets/manifest.json")?;
        let main = read(&root, "scenes/main.scene.json")?;
        let bindings = read(&root, "input/actions.json")?;
        if name == "empty" {
            assert_eq!(assets["assets"], json!([]));
            assert_eq!(main["entities"], json!([]));
            assert_eq!(bindings["actions"], json!({}));
        } else {
            assert_eq!(
                entity(&main, "player_camera").unwrap()["components"]["Camera"]["follow"],
                "player"
            );
            let actor = &entity(&main, "player").unwrap()["components"];
            assert_eq!(actor["Transform"]["translation"], json!([0, 0, 3]));
            assert_eq!(actor["Renderable"]["asset"], "ronin");
            assert_eq!(actor["Animator"]["clip"], "idle");
            assert_eq!(
                entity(&main, "ground").unwrap()["components"]["Collider"]["source"],
                "asset"
            );
            assert!(bindings["actions"]["move_x"].is_object());
            assert_eq!(assets["assets"].as_array().unwrap().len(), 3);
            for spec in assets["assets"].as_array().unwrap() {
                assert_eq!(spec["license"], env!("CARGO_PKG_LICENSE"));
                let id = spec["id"].as_str().unwrap();
                assert!(matches!(id, "floor" | "garden" | "ronin"));
                let runtime = RuntimeSource {
                    glb: &fs::read(root.join(spec["glb"].as_str().unwrap()))?,
                    manifest: &fs::read(root.join(spec["manifest"].as_str().unwrap()))?,
                }
                .prepare(id.into())?;
                match id {
                    "ronin" => {
                        for clip in ["idle", "walk"] {
                            assert!(runtime.bundle.clips.iter().any(|c| c.id == clip));
                        }
                    }
                    "floor" => assert!(!runtime.bundle.colliders.is_empty()),
                    _ => (),
                }
            }
            let script = fs::read_to_string(root.join("src/main.ts"))?;
            assert!(script.contains("@ronin/sdk"));
            assert_eq!(
                fs::read_to_string(root.join("sdk.d.ts"))?,
                ronin_sdk::DECLARATIONS
            );
            assert!(!root.join("src/main.rs").exists());
            assert!(!root.join("scripts/game.json").exists());
            assert!(
                main["entities"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|e| e["components"].get("Interaction").is_none())
            );
            for name in [
                "gate_frame",
                "reward_chest",
                "altar",
                "key_taken",
                "seal",
                "victory",
            ] {
                assert!(!script.contains(name));
                assert!(entity(&main, name).is_none());
            }
            continue;
        }
        assert!(entity(&main, "reward_chest").is_none());
        let test = Command::new(env!("CARGO"))
            .args(["test", "--offline", "--quiet"])
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", root.join("target"))
            .output()?;
        assert!(
            test.status.success(),
            "{}",
            String::from_utf8_lossy(&test.stderr)
        );
    }
    Ok(())
}

#[test]
fn relocated_courtyard_has_valid_sources_and_sealed_runtime_pairs() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("shrine");
    create(&root, "courtyard")?;
    let relocated = tmp.path().join("relocated");
    fs::rename(root, &relocated)?;
    let inventory = read(&relocated, "assets/manifest.json")?;
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    assert_eq!(inventory, read(&original, "assets/manifest.json")?);
    let mut ids = BTreeSet::new();
    for item in inventory["assets"].as_array().unwrap() {
        let id = item["id"].as_str().unwrap();
        assert!(ids.insert(id));
        assert_eq!(item.as_object().unwrap().len(), 7);
        for field in ["source", "glb", "manifest"] {
            let relative = Path::new(item[field].as_str().unwrap());
            assert!(
                fs::read(original.join(relative))? == fs::read(relocated.join(relative))?,
                "copied asset differs from the recorded example: {id}/{field}"
            );
            assert!(
                relative
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
            );
        }
        let source = relocated.join(item["source"].as_str().unwrap());
        let bytes = fs::read(&source)?;
        assert_eq!(item["source_hash"], blake3::hash(&bytes).to_hex().as_str());
        let runtime = RuntimeSource {
            glb: &fs::read(relocated.join(item["glb"].as_str().unwrap()))?,
            manifest: &fs::read(relocated.join(item["manifest"].as_str().unwrap()))?,
        }
        .prepare(id.into())?;
        let original = if matches!(id, "hero" | "ronin") {
            HeroSource::open(&source)?.prepare(id.into())?
        } else {
            RecipeSource::open(&source)?.prepare(id.into())?
        };
        assert_eq!(runtime.revision, original.revision, "{id}");
        assert_eq!(runtime.bindings, original.bindings, "{id}");
        assert_eq!(runtime.bundle.colliders, original.bundle.colliders, "{id}");
    }
    assert_eq!(
        ids,
        BTreeSet::from([
            "hero",
            "ronin",
            "gate_frame",
            "narrow",
            "chest_oak",
            "key",
            "altar",
            "wall",
            "floor",
            "garden"
        ])
    );
    Ok(())
}

#[test]
fn scene_variants_differ_only_in_the_fixture_conditions() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("room");
    create(&root, "courtyard")?;
    let wide = read(&root, "scenes/courtyard.scene.json")?;
    let narrow = read(&root, "scenes/narrow_gate.scene.json")?;
    let locked = read(&root, "scenes/locked_gate.scene.json")?;
    for (id, at) in [
        ("player", [0, 0, 4]),
        ("key", [0, 0, 2]),
        ("gate_frame", [0, 0, 0]),
        ("altar", [3, 0, -6]),
        ("reward_chest", [0, 0, -6]),
    ] {
        assert_eq!(
            entity(&wide, id).unwrap()["components"]["Transform"]["translation"],
            json!(at)
        );
    }
    assert!(entity(&locked, "key").is_none());
    assert_eq!(
        entity(&locked, "player").unwrap()["components"]["Transform"]["translation"],
        json!([0, 0, 1])
    );
    assert_eq!(
        read(&root, "tests/locked_gate.json")?["fixture"],
        "locked_gate"
    );
    assert_eq!(
        read(&root, "prefabs/chest_oak.prefab.json")?["extends"],
        "chest"
    );
    assert_eq!(
        entity(&wide, "reward_chest").unwrap()["prefab"],
        "chest_oak"
    );
    let mut expected = wide;
    expected["scene_id"] = json!("narrow_gate");
    let gate = expected["entities"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["id"] == "gate_frame")
        .unwrap();
    assert_eq!(gate["components"]["Renderable"]["asset"], "gate_frame");
    gate["components"]["Renderable"]["asset"] = json!("narrow");
    assert_eq!(narrow, expected);
    Ok(())
}

#[test]
fn publication_is_exclusive_and_cleans_up_failed_work() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("project");
    assert!(create(&root, "unknown").is_err());
    assert!(
        install_project(&root, |stage| {
            fs::write(stage.join("partial"), b"pending")?;
            anyhow::bail!("injected failure")
        })
        .is_err()
    );
    assert_eq!(fs::read_dir(tmp.path())?.count(), 0);
    let barrier = Barrier::new(4);
    let successes = thread::scope(|scope| {
        let requests = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    create(&root, "empty")
                })
            })
            .collect::<Vec<_>>();
        requests
            .into_iter()
            .map(|r| r.join().unwrap())
            .filter(Result::is_ok)
            .count()
    });
    assert_eq!(successes, 1);
    fs::write(root.join("ronin.toml"), b"edited")?;
    assert!(create(&root, "courtyard").is_err());
    assert_eq!(fs::read(root.join("ronin.toml"))?, b"edited");
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_parent_or_destination_is_rejected() -> Result<()> {
    use std::os::unix::fs::symlink;
    let tmp = tempdir()?;
    let alias = tmp.path().join("alias");
    symlink(tmp.path(), &alias)?;
    assert!(create(&alias.join("escaped"), "empty").is_err());
    assert!(!tmp.path().join("escaped").exists());
    let broken = tmp.path().join("broken");
    symlink(tmp.path().join("missing"), &broken)?;
    assert!(create(&broken, "empty").is_err());
    assert!(broken.is_symlink());
    Ok(())
}
