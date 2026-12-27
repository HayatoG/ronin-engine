use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(root: &Path, args: &[&str], pass: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ronin"))
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.success(), pass, "{args:?}: {v}");
    assert_eq!(v["ok"], pass);
    v
}

#[test]
fn clean_templates_and_stable_scene_ids() {
    for template in ["empty", "third-person", "courtyard"] {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("game");
        let create = ["new", "game", "--template", template];
        let first = run(folder.path(), &create, true);
        let checked = run(&root, &["check"], true);
        assert_eq!(first["revision"], checked["revision"]);
        run(folder.path(), &create, false);
        assert_eq!(checked, run(&root, &["check"], true));
        let map = run(&root, &["inspect"], true);
        let size = map["result"]["count"].as_u64().unwrap();
        if template == "empty" {
            assert_eq!(size, 0);
        } else {
            assert!(map["result"]["entities"]["player"].is_object());
        }
        if template != "empty" {
            assert!(root.join("src/main.ts").is_file());
            assert!(root.join("scripts/game.json").is_file());
            assert!(!root.join("src/main.rs").exists());
            let scenario = if template == "courtyard" {
                "complete_run"
            } else {
                "walk"
            };
            let result = run(&root, &["test", "--scenario", scenario], true);
            assert_eq!(result["result"]["ok"], true);
            if template == "third-person" {
                assert_eq!(checked["result"]["assets"], 3);
                assert_eq!(map["result"]["entities"]["player"]["asset"], "ronin");
                assert_eq!(map["result"]["entities"]["ground"]["asset"], "floor");
                let state = &result["result"]["final"];
                assert_eq!(state["objective"], "Explore o jardim");
                assert_eq!(state["grounded"], true);
                assert!(
                    state["position"][2].as_f64().unwrap().abs() < 0.01,
                    "{state}"
                );
                assert_eq!(state["walking"], false);
                assert_eq!(result["result"]["events"], json!([]));
            }
        } else {
            let program = root.join("src/main.rs");
            let test = folder
                .path()
                .join(format!("rust-test{}", std::env::consts::EXE_SUFFIX));
            // Compile only the freshly generated, trusted local template.
            assert!(
                Command::new("rustc")
                    .arg("--edition=2024")
                    .arg("--test")
                    .arg(program)
                    .arg("-o")
                    .arg(&test)
                    .status()
                    .unwrap()
                    .success()
            );
            assert!(Command::new(test).output().unwrap().status.success());
        }
        if template == "courtyard" {
            let q = [
                "inspect",
                "--scene",
                "courtyard",
                "--entity",
                "reward_chest",
            ];
            let one = run(&root, &q, true);
            assert_eq!(one, run(&root, &q, true));
            let chest = &one["result"]["entity"];
            assert_eq!(chest["position"], json!([0., 0., -6.]));
            assert_eq!(chest["asset"], "chest_oak");
            assert!(chest["origins"].is_object() && chest["bounds"].is_object());
            for name in ["narrow_gate", "locked_gate"] {
                let m = run(&root, &["inspect", "--scene", name], true);
                let e = &m["result"]["entities"];
                assert_eq!(
                    e["gate_frame"]["asset"],
                    if name == "narrow_gate" {
                        "narrow"
                    } else {
                        "gate_frame"
                    }
                );
                assert_eq!(e.get("key").is_none(), name == "locked_gate");
            }
            let orphan = root.join("prefabs/orphan.prefab.json");
            fs::write(
                &orphan,
                br#"{"schema_version":99,"prefab_id":"orphan","components":{}}"#,
            )
            .unwrap();
            run(&root, &["check"], false);
            fs::remove_file(orphan).unwrap();
            let narrow = root.join("assets/source/narrow.forge.json");
            let before = fs::read(&narrow).unwrap();
            let mut v: Value = serde_json::from_slice(&before).unwrap();
            v["parameters"]["clear_width_m"] = json!(0.9);
            fs::write(&narrow, serde_json::to_vec(&v).unwrap()).unwrap();
            run(&root, &["test", "--scenario", "narrow_gate"], false);
            fs::write(&narrow, before).unwrap();
            let prefab = root.join("prefabs/wall.prefab.json");
            let inherited = fs::read(&prefab).unwrap();
            let mut wall: Value = serde_json::from_slice(&inherited).unwrap();
            wall["components"]["Tag"]["value"] = json!("inherited");
            fs::write(&prefab, serde_json::to_vec(&wall).unwrap()).unwrap();
            let updated = run(&root, &["inspect"], true);
            let items = &updated["result"]["entities"];
            assert_eq!(
                items["wall_left"]["components"]["Tag"]["value"],
                "inherited"
            );
            assert_eq!(
                items["wall_right"]["components"]["Tag"]["value"],
                "east_wall"
            );
            assert_eq!(
                items["wall_left"]["revision"],
                items["wall_right"]["revision"]
            );
            assert_ne!(map["revision"], updated["revision"]);
            fs::write(prefab, inherited).unwrap();
            let file = root.join("scenes/courtyard.scene.json");
            let original = fs::read(&file).unwrap();
            let mut v: Value = serde_json::from_slice(&original).unwrap();
            v["entities"][0]["components"]["Renderable"] = json!({"asset":"missing"});
            fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
            run(&root, &["check"], false);
            fs::write(file, original).unwrap();
            assert_eq!(checked, run(&root, &["check"], true));
        }
    }
}
