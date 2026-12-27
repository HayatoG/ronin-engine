use super::*;
use std::path::PathBuf;

fn example(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(id)
}

fn record(game: &mut Game, replay: &mut Replay, frame: &InputFrame) -> Result<()> {
    game.step(frame)?;
    replay.push(frame, game)
}

// The complete_run path approaches the locked gate, opens it, walks to the
// chest and deposits the seal. Identical inputs stop at the narrow gate.
fn walk(t: u64) -> InputFrame {
    let mut frame = InputFrame::default();
    match t {
        1..=60 | 126..=245 => frame.movement[1] = 1.,
        260..=319 => frame.movement[0] = 1.,
        _ => {}
    }
    if matches!(t, 24 | 62 | 248 | 322) {
        frame.held.insert("interact".into());
    }
    frame
}

#[test]
fn seek_from_a_gate_contact_matches_the_entire_suffix_across_a_scene_change() -> Result<()> {
    let root = example("courtyard");
    let mut game = Game::open(&root, "narrow_gate", 48291)?;
    let mut replay = Replay::new(&root, &game)?;
    let mut observations = vec![game.snapshot()];
    let mut collision = None;
    for t in 1..=860 {
        if t == 361 {
            assert!(!game.state.flags.crossed);
            replay.change("courtyard")?;
            game = Game::open(&root, "courtyard", game.seed)?;
        }
        let frame = walk(game.tick() + 1);
        record(&mut game, &mut replay, &frame)?;
        if t <= 245
            && collision.is_none()
            && game
                .state
                .contacts
                .iter()
                .any(|v| v.starts_with("gate_frame/"))
        {
            replay.mark("Contato com o portão")?;
            collision = Some(t);
        }
        observations.push(game.snapshot());
    }
    let hit = collision.expect("narrow gate must stop the capsule");
    assert!((126..=245).contains(&hit));
    assert!(game.state.flags.victory && game.state.flags.crossed);
    assert!(game.state.clips.contains_key("reward_chest"));
    assert_eq!(replay.scenes[&361], "courtyard");
    assert_eq!(replay.markers[0]["tick"], hit);
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("execução/contato.json");
    replay.write(&file)?;
    let disk = Replay::read(&file)?;
    assert_eq!(serde_json::to_value(&disk)?, serde_json::to_value(&replay)?);
    let mut resumed = disk.seek(&root, hit, false)?;
    assert_eq!(resumed.snapshot(), observations[hit as usize]);
    resumed.sim.set_paused(true);
    for t in (hit + 1)..=860 {
        disk.advance(&root, &mut resumed, t, false)?;
        assert!(resumed.sim.paused());
        assert_eq!(
            resumed.snapshot(),
            observations[t as usize],
            "global tick {t}"
        );
    }
    assert!(860 - hit >= 600);
    assert_eq!(resumed.tick(), 500);
    Ok(())
}

#[test]
fn seek_before_typescript_timer_deadline_retains_objective_and_transition_tick() -> Result<()> {
    let root = example("lanterns");
    let mut game = Game::open(&root, "main", 111)?;
    let mut replay = Replay::new(&root, &game)?;
    let mut observations = vec![game.snapshot()];
    for tick in 1..=60 {
        let mut frame = InputFrame::default();
        if tick == 2 {
            frame.held.insert("interact".into());
        }
        record(&mut game, &mut replay, &frame)?;
        observations.push(game.snapshot());
    }
    assert_eq!(observations[2]["script_state"]["mensagem_ate"], 50);
    assert_ne!(observations[49]["objective"], observations[50]["objective"]);
    let mut game = replay.seek(&root, 3, false)?;
    for t in 4..=60 {
        replay.advance(&root, &mut game, t, false)?;
        assert_eq!(game.snapshot(), observations[t as usize]);
    }
    Ok(())
}

#[test]
fn initial_metadata_and_revision_must_match_except_for_explicit_cross_runs() -> Result<()> {
    let root = example("courtyard");
    let mut game = Game::open(&root, "courtyard", u64::MAX)?;
    let mut replay = Replay::new(&root, &game)?;
    assert_eq!(replay.header["seed"], u64::MAX);
    assert_eq!(
        replay.header["input_map"]["actions"]["interact"]["keyboard"],
        "KeyE"
    );
    for key in [
        "build_hash",
        "config_hash",
        "input_hash",
        "controller_hash",
        "script_hash",
        "assets_hash",
        "project_revision",
        "scene_revision",
    ] {
        assert!(blake3::Hash::from_hex(replay.header[key].as_str().unwrap()).is_ok());
    }
    record(&mut game, &mut replay, &walk(1))?;
    assert!(Replay::new(&root, &game).is_err());
    assert!(replay.push(&walk(2), &game).is_err());
    assert!(replay.seek(&root, 2, false).is_err());
    assert!(replay.advance(&root, &mut game, 1, false).is_err());
    for key in [
        "project_revision",
        "profile",
        "platform",
        "build_hash",
        "script_hash",
        "controller_hash",
    ] {
        let mut changed = replay.clone();
        changed.header[key] = json!("0".repeat(64));
        let error = changed.start(&root, false).err().unwrap().to_string();
        assert!(
            error.contains("E_REPLAY_INCOMPATIBLE") && error.contains(key),
            "{error}"
        );
    }
    let mut changed = replay.clone();
    changed.header["project_revision"] = json!("0".repeat(64));
    changed.digests.insert(1, "0".repeat(64));
    assert_eq!(changed.seek(&root, 1, true)?.snapshot(), game.snapshot());
    game.project.revision = "0".repeat(64);
    game.step(&walk(2))?;
    assert!(replay.push(&walk(2), &game).is_err());
    assert_eq!(replay.inputs.len(), 1);
    Ok(())
}

#[test]
fn a_new_branch_changes_only_the_future_and_divergence_names_the_first_tick() -> Result<()> {
    let root = example("courtyard");
    let mut game = Game::open(&root, "courtyard", 91)?;
    let mut replay = Replay::new(&root, &game)?;
    replay.mark("origin")?;
    for t in 1..=5 {
        record(&mut game, &mut replay, &walk(t))?;
        replay.mark("step")?;
    }
    assert_eq!(replay.branch(0)?.markers.len(), 1);
    let mut fork = replay.branch(2)?;
    let mut changed = replay.seek(&root, 2, false)?;
    assert_eq!(fork.markers.len(), 3);
    let alternative = InputFrame {
        movement: [1., 0.],
        ..Default::default()
    };
    record(&mut changed, &mut fork, &alternative)?;
    assert_eq!(fork.seek(&root, 3, false)?.snapshot(), changed.snapshot());
    assert_eq!(replay.seek(&root, 5, false)?.snapshot(), game.snapshot());
    assert_ne!(fork.digests[&3], replay.digests[&3]);
    replay.inputs[2] = alternative;
    replay.inputs[3] = InputFrame::default();
    let error = replay.seek(&root, 5, false).err().unwrap().to_string();
    assert!(error.contains("E_REPLAY_DIVERGENCE: tick 3,"), "{error}");
    Ok(())
}

#[test]
fn malformed_or_partial_recordings_cannot_replace_the_last_good_file() -> Result<()> {
    let root = example("courtyard");
    let mut game = Game::open(&root, "locked_gate", 123)?;
    let mut replay = Replay::new(&root, &game)?;
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("record.json");
    replay.write(&file)?;
    assert!(Replay::read(&file)?.inputs.is_empty());
    record(&mut game, &mut replay, &InputFrame::default())?;
    replay.write(&file)?;
    let good = fs::read(&file)?;
    assert!(replay.mark("  ").is_err());
    assert!(replay.change("../outside").is_err());
    let mut altered = replay.clone();
    altered.change("courtyard")?;
    assert!(altered.change("locked_gate").is_err());
    assert!(altered.write(&file).is_err());
    for (key, data) in [
        ("schema_version", json!(2)),
        ("digests", json!({})),
        ("scenes", json!({"0":"main"})),
        ("header", json!({})),
        ("markers", json!([{"tick":2,"label":"out-of-range"}])),
        ("inputs", json!([{"movement":[3,0]}])),
    ] {
        let mut value = serde_json::to_value(&replay)?;
        value[key] = data;
        let invalid: Replay = serde_json::from_value(value)?;
        assert!(invalid.write(&file).is_err(), "{key}");
    }
    assert_eq!(fs::read(&file)?, good);
    fs::write(&file, &good[..good.len() / 2])?;
    assert!(Replay::read(&file).is_err());
    let mut unknown = serde_json::to_value(&replay)?;
    unknown["checkpoints"] = json!([{"tick":0,"world":"untrusted"}]);
    assert!(serde_json::from_value::<Replay>(unknown).is_err());
    Ok(())
}
