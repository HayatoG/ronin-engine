use super::*;
use std::path::PathBuf;

fn examples(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

fn record(scene: &str, count: u64, change: Option<u64>) -> Result<Replay> {
    let root = examples("courtyard");
    let mut game = Game::open(&root, scene, 48291)?;
    let mut replay = Replay::new(&root, &game)?;
    for tick in 1..=count {
        if Some(tick) == change {
            replay.change("locked_gate")?;
            game = Game::open(&root, "locked_gate", game.seed)?;
        }
        let mut frame = InputFrame::default();
        if matches!(tick,1..=60|126..=245) {
            frame.movement[1] = 1.;
        }
        if matches!(tick, 24 | 62) {
            frame.held.insert("interact".into());
        }
        game.step(&frame)?;
        replay.push(&frame, &game)?;
        if tick == 24 || tick == 63 || Some(tick) == change {
            replay.mark(&format!("mark-{tick}"))?;
        }
    }
    Ok(replay)
}

#[test]
fn cross_finds_the_contact_and_strict_rejects_mismatched_headers() -> Result<()> {
    let root = examples("courtyard");
    let wide = record("courtyard", 170, None)?;
    let narrow = record("narrow_gate", 170, None)?;
    assert!(
        compare(&root, &wide, &root, &narrow, false)
            .unwrap_err()
            .to_string()
            .contains("E_REPLAY_INCOMPATIBLE")
    );
    let report = compare(&root, &wide, &root, &narrow, true)?;
    let first = &report["first"];
    assert_eq!(report["equal"], false, "{report}");
    assert!(first["tick"].as_u64().is_some_and(|t| t > 125), "{report}");
    let path = first["field"].as_str().unwrap();
    assert!(
        path.starts_with("/position/") || path.starts_with("/contacts/"),
        "{report}"
    );
    assert_eq!(first["entity"], "player");
    assert_ne!(first["left"], first["right"]);
    let mut changed = wide.clone();
    changed.header["project_revision"] = json!("b".repeat(64));
    assert!(compare(&root, &wide, &root, &changed, false).is_err());
    assert_eq!(compare(&root, &wide, &root, &changed, true)?["equal"], true);
    Ok(())
}

#[test]
fn gameplay_outranks_an_earlier_inert_button_and_reduction_is_exact() -> Result<()> {
    let root = examples("courtyard");
    let original = record("courtyard", 70, Some(66))?;
    let mut button = original.inputs[1].clone();
    button.held.insert("unused".into());
    let inert = branch(&root, &original, 2, &button)?;
    let input = compare(&root, &original, &root, &inert, false)?;
    assert_eq!(input["first"]["field"], "/input/held/0");
    assert_eq!(input["first"]["tick"], 2);
    assert!(!input["first"]["left_present"].as_bool().unwrap());
    let mut frame = original.inputs[23].clone();
    frame.held.clear();
    let altered = branch(&root, &inert, 24, &frame)?;
    assert_eq!(original.markers, altered.markers);
    assert_eq!(original.scenes, altered.scenes);
    assert!(original.inputs[23].held.contains("interact"));
    assert_eq!(original.digests[&66], altered.digests[&66]);
    assert_ne!(original.digests[&24], altered.digests[&24]);
    let report = compare(&root, &original, &root, &altered, false)?;
    assert_eq!(report["first"]["tick"], 24, "{report}");
    assert_eq!(report["first"]["field"], "/flags/key_taken");
    let prefix = prefix(&root, &altered, 24)?;
    assert_eq!(prefix.inputs, altered.inputs[..24]);
    assert!(prefix.scenes.is_empty());
    assert_eq!(prefix.markers, original.markers[..1]);
    assert_eq!(prefix.digests[&24], altered.digests[&24]);
    assert_eq!(
        compare(&root, &prefix, &root, &altered, false)?["first"]["tick"],
        25
    );
    assert!(branch(&root, &original, 0, &frame).is_err());
    assert!(branch(&root, &original, 71, &frame).is_err());
    Ok(())
}

#[test]
fn context_follows_scene_reset_and_verified_suffix_for_six_hundred_ticks() -> Result<()> {
    let root = examples("courtyard");
    let replay = record("narrow_gate", 670, Some(185))?;
    let mut resumed = replay.seek(&root, 70, false)?;
    assert_eq!(resumed.state.gate_ticks, 8);
    let mut blocked = false;
    for tick in 71..=670 {
        replay.advance(&root, &mut resumed, tick, false)?;
        assert_eq!(resumed.sim.digest(), replay.digests[&tick]);
        if tick < 185 {
            blocked |= resumed
                .state
                .contacts
                .iter()
                .any(|id| id.starts_with("gate_frame"));
        }
    }
    assert!(blocked);
    let window = context(&root, &replay, 186, 4)?;
    assert_eq!(window["frames"][0]["tick"], 182);
    assert_eq!(window["frames"][2]["local_tick"], 184);
    assert_eq!(window["frames"][3]["local_tick"], 1);
    assert_eq!(window["frames"][3]["scene"], "locked_gate");
    assert_eq!(
        window["frames"][3]["input"],
        serde_json::to_value(&replay.inputs[184])?
    );
    assert_eq!(window["markers"][2]["label"], "mark-185");
    let event = context(&root, &replay, 24, 1)?;
    assert!(
        event["frames"][1]["events"]
            .as_array()
            .unwrap()
            .contains(&json!("key_collected"))
    );
    assert_eq!(event["markers"].as_array().unwrap().len(), 1);
    let bounded = context(&root, &replay, 186, u64::MAX)?;
    assert_eq!(bounded["truncated"], true);
    assert!(serde_json::to_vec(&bounded)?.len() < 64 * 1024);
    assert_eq!(
        bounded["frames"].as_array().unwrap().last().unwrap()["tick"],
        186
    );
    assert!(context(&root, &replay, 671, 0).is_err());
    Ok(())
}

#[test]
fn script_timer_survives_seek_and_reaches_the_same_deadline() -> Result<()> {
    let root = examples("lanterns");
    let mut game = Game::open(&root, "main", 48291)?;
    let mut replay = Replay::new(&root, &game)?;
    for tick in 1..=54 {
        let mut frame = InputFrame::default();
        if tick == 2 {
            frame.held.insert("interact".into());
        }
        game.step(&frame)?;
        replay.push(&frame, &game)?;
    }
    let mut resumed = replay.seek(&root, 10, false)?;
    assert_eq!(resumed.state.script_state["mensagem_ate"], 50);
    let previous = resumed.state.objective.clone();
    for tick in 11..=54 {
        replay.advance(&root, &mut resumed, tick, false)?;
        assert_eq!(resumed.state.objective == previous, tick < 50);
    }
    assert_eq!(resumed.state, game.state);
    Ok(())
}

#[test]
fn json_pointer_escapes_script_keys_and_distinguishes_absent_null() {
    let diff = difference("", Some(&json!({"~/x":null})), Some(&json!({}))).unwrap();
    assert_eq!(diff["field"], "/~0~1x");
    assert_eq!(diff["left_present"], true);
    assert_eq!(diff["right_present"], false);
}
