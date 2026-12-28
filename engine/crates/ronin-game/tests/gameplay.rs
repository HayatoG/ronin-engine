use anyhow::Result;
use ronin_core::InputFrame;
use ronin_game::{Direction, Game, save};
use ronin_project::{Program, Project};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::tempdir;

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard")
}

fn tape() -> Result<Vec<InputFrame>> {
    let recording: Value = serde_json::from_slice(&fs::read(
        example().join("../../../.ronin/evidence/E18/complete_run.replay.json"),
    )?)?;
    Ok(serde_json::from_value(recording["inputs"].clone())?)
}

// Resolve a private copy of the scene against the same immutable asset table.
fn variant(mut project: Project, entities: Value, code: Option<&str>) -> Result<Game> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("scenes"))?;
    fs::create_dir(root.join("prefabs"))?;
    for file in fs::read_dir(example().join("prefabs"))? {
        let f = file?;
        fs::copy(f.path(), root.join("prefabs").join(f.file_name()))?;
    }
    let scene = json!({"schema_version":1,"scene_id":"custom","entities":entities});
    fs::write(
        root.join("scenes/custom.scene.json"),
        serde_json::to_vec(&scene)?,
    )?;
    if let Some(code) = code {
        project.program = Some(Arc::new(Program::new(
            "test".into(),
            "test".into(),
            format!("var Ronin={{default:function(req){{ {code} }} }};"),
            String::new(),
        )));
    }
    Game::from_project(root, project, "custom", 48291)
}

#[test]
fn renamed_instances_and_other_passages_do_not_change_the_story() -> Result<()> {
    let root = example();
    let mut scene: Value =
        serde_json::from_slice(&fs::read(root.join("scenes/courtyard.scene.json"))?)?;
    let entities = scene["entities"].as_array_mut().unwrap();
    for (old, new) in [
        ("key", "jade"),
        ("gate_frame", "norte"),
        ("reward_chest", "cofre"),
        ("altar", "destino"),
        ("ground", "piso"),
    ] {
        entities.iter_mut().find(|row| row["id"] == old).unwrap()["id"] = json!(new);
    }
    // One volume between the opened door and the approach, another rotated
    // perpendicular to the walk from the chest. Neither has a story role.
    entities.push(json!({"id":"entrada","components":{
        "Transform":{"translation":[0,0,0.78]},
        "Passage":{"half_extents_m":[1,1,0.06]}}}));
    entities.push(json!({"id":"leste","components":{
        "Transform":{"translation":[1.5,0,-5],"rotation_xyzw":[0,-0.70710677,0,0.70710677],"scale":[2,1,0.5]},
        "Passage":{"half_extents_m":[0.25,1,0.2]}}}));
    let mut game = variant(
        ronin_project::load_runtime(&root)?,
        scene["entities"].take(),
        None,
    )?;
    let mut passages = vec![];
    let mut domains = vec![];
    for frame in tape()? {
        game.step(&frame)?;
        for event in &game.state.event_records {
            let target = event.target.clone().unwrap();
            assert_eq!(event.source, "player");
            if event.name == "passage" {
                assert_eq!(event.direction, Some(Direction::Forward));
                if target == "entrada" {
                    assert!(!game.state.flags.crossed);
                }
                passages.push(target);
            } else {
                let msg = game
                    .sim
                    .presentation()
                    .iter()
                    .find(|x| x.name == event.name)
                    .unwrap();
                assert_eq!(msg.data["target"], target);
                assert_eq!(msg.data["position"], json!(game.position(&target)?));
                domains.push((game.tick(), event.name.clone(), target));
            }
        }
    }
    assert_eq!(passages, ["entrada", "norte", "leste"]);
    assert_eq!(
        json!(domains),
        json!([
            [24, "key_collected", "jade"],
            [62, "gate_opened", "norte"],
            [157, "gate_crossed", "norte"],
            [248, "seal_collected", "cofre"],
            [322, "victory", "destino"]
        ])
    );
    assert_eq!(game.state.clips["norte"].1, 62);
    assert_eq!(game.state.clips["cofre"].1, 248);
    assert!(game.state.flags.victory);
    assert_eq!(game.state.contacts, ["piso/surface"]);
    Ok(())
}

#[test]
fn repeated_button_edges_neither_grant_nor_spend_twice() -> Result<()> {
    let mut game = Game::open(&example(), "courtyard", 48291)?;
    let mut events = vec![];
    for (i, mut frame) in tape()?.into_iter().enumerate() {
        if [26, 64, 250, 324].contains(&(i + 1)) {
            frame.held.insert("interact".into());
        }
        game.step(&frame)?;
        events.extend(game.state.events.clone());
        assert!(game.state.items.values().all(|&n| n <= 1));
    }
    assert_eq!(
        events,
        [
            "key_collected",
            "interaction_denied",
            "gate_opened",
            "interaction_denied",
            "gate_crossed",
            "seal_collected",
            "interaction_denied",
            "victory",
            "interaction_denied"
        ]
    );
    assert_eq!(game.state.items.values().sum::<u32>(), 0);
    Ok(())
}

#[test]
fn independent_animations_and_duplicate_event_names_keep_their_own_endpoints() -> Result<()> {
    let entities = json!([
        {"id":"a","prefab":"chest_oak","components":{"Transform":{"translation":[-2,0,0]}}},
        {"id":"b","prefab":"chest_oak","components":{"Transform":{"translation":[2,0,0]}}}
    ]);
    let code = r#"
        if(req.tick===1) return {sdk_major:req.sdk_major,commands:[
            {op:"play",entity:"a",clip:"open"},
            {op:"emit_from",source:"a",target:"b",name:"signal",data:1},
            {op:"emit_from",source:"b",target:"a",name:"signal",data:2}
        ]};
        return {sdk_major:req.sdk_major,commands:req.tick===31?[{op:"play",entity:"b",clip:"open"}]:[]};
    "#;
    let mut g = variant(
        ronin_project::load_runtime(&example())?,
        entities,
        Some(code),
    )?;
    let closed = g.level.collider_pose("b/lid")?.rotation;
    g.step(&Default::default())?;
    assert_eq!(g.state.events, ["signal", "signal"]);
    for (i, (from, to)) in [("a", "b"), ("b", "a")].into_iter().enumerate() {
        let msg = &g.sim.presentation()[i];
        assert_eq!(msg.entity.0, from);
        assert_eq!(msg.data["target"], to);
        assert_eq!(msg.data["position"], json!(g.position(to)?));
        assert_eq!(g.state.event_records[i].data, i + 1);
    }
    for _ in 0..30 {
        g.step(&Default::default())?;
    }
    let half = g.level.collider_pose("a/lid")?.rotation;
    assert_ne!(closed, half);
    assert_eq!(closed, g.level.collider_pose("b/lid")?.rotation);
    for _ in 0..30 {
        g.step(&Default::default())?;
    }
    assert_eq!(half, g.level.collider_pose("b/lid")?.rotation);
    assert_ne!(half, g.level.collider_pose("a/lid")?.rotation);
    Ok(())
}

#[test]
fn empty_game_and_unrelated_scripts_do_not_inherit_story_data() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("scenes"))?;
    fs::write(
        root.join("ronin.toml"),
        r#"[project]
schema_version = 1
id = "empty"
entry_scene = "scenes/main.scene.json"
[simulation]
tick_hz = 60
seed = 9
[gameplay]
language = "rust"
entry = "main.rs"
sdk_major = 1
[assets]
manifest = "manifest.json"
"#,
    )?;
    fs::write(root.join("main.rs"), "fn main() {}")?;
    fs::write(
        root.join("manifest.json"),
        r#"{"schema_version":1,"assets":[]}"#,
    )?;
    fs::write(
        root.join("scenes/main.scene.json"),
        r#"{"schema_version":1,"scene_id":"main","entities":[]}"#,
    )?;
    let mut empty = Game::open(root, "main", 9)?;
    let pressed = InputFrame {
        held: ["interact".into()].into(),
        ..Default::default()
    };
    for _ in 0..2 {
        let state = empty.snapshot();
        assert_eq!(state["flags"], json!({}));
        assert_eq!(state["inventory"], json!({}));
        for key in ["gate_ticks", "lid_ticks", "crossing"] {
            assert!(state.get(key).is_none());
        }
        assert!(
            empty.state.events.is_empty()
                && empty.state.clips.is_empty()
                && empty.world().is_empty()
        );
        empty.step(&pressed)?;
    }
    let file = root.join("save");
    save::write(&empty, &file)?;
    assert_eq!(empty.snapshot(), save::read(root, &file)?.snapshot());
    let scene = json!([{"id":"player"},{"id":"key","components":{"Interaction":{"action":"swap","target":"box"},"Transform":{"translation":[0,0,-1]}}},{"id":"box"}]);
    let mut bare = variant(empty.project.clone(), scene.clone(), None)?;
    bare.step(&pressed)?;
    assert!(bare.state.events.is_empty() && bare.state.items.is_empty());
    assert_eq!(bare.snapshot()["flags"], json!({}));
    let mut project = empty.project;
    project.language = "typescript".into();
    let code = r#"
        const hit=req.interactions[0];
        if(Object.keys(req.flags).length || Object.keys(req.inventory).length ||
           hit.action!=="swap" || hit.entity!=="key" || hit.target!=="box") throw new Error("unexpected snapshot");
        return {commands:[{op:"flag",key:"crossed",value:true},{op:"item",entity:"player",item:"key",delta:5}]};
    "#;
    let mut other = variant(project, scene, Some(code))?;
    other.step(&pressed)?;
    assert_eq!(other.state.items["key"], 5);
    assert_eq!(other.state.custom_flags.len(), 1);
    assert!(!other.state.flags.gate_open);
    assert!(other.state.events.is_empty());
    Ok(())
}

#[test]
fn old_slot_mid_passage_resumes_once_and_is_not_rewritten() -> Result<()> {
    let tmp = tempdir()?;
    let slot = tmp.path().join("old");
    let bytes = include_bytes!("fixtures/save-v1.json");
    fs::write(&slot, bytes)?;
    let (mut game, report) = save::read_with_report(&example(), &slot)?;
    assert_eq!(report["migrated_from"], 1);
    assert_eq!(game.tick(), 152);
    assert_eq!(game.state.traversing["gate_frame"], Direction::Forward);
    let new = tmp.path().join("new");
    assert_eq!(save::write(&game, &new)?["schema_version"], 2);
    game = save::read(&example(), &new)?;
    let mut seen = vec![];
    for input in &tape()?[152..] {
        game.step(input)?;
        for name in &game.state.events {
            seen.push((game.tick(), name.clone()));
        }
    }
    assert_eq!(
        json!(seen),
        json!([
            [157, "gate_crossed"],
            [248, "seal_collected"],
            [322, "victory"]
        ])
    );
    assert_eq!(fs::read(slot)?, bytes);
    Ok(())
}

#[test]
fn incompatible_vm_response_rolls_back_the_tick() -> Result<()> {
    let mut game = variant(
        ronin_project::load_runtime(&example())?,
        json!([]),
        Some(r#"return {sdk_major:99,commands:[{op:"flag",key:"changed",value:true}]};"#),
    )?;
    let before = game.snapshot();
    let error = game.step(&InputFrame::default()).unwrap_err();
    assert!(format!("{error:#}").contains("E_SDK_VERSION"), "{error:#}");
    assert_eq!(game.snapshot(), before);
    Ok(())
}
