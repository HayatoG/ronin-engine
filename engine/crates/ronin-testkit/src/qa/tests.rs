use super::*;
use std::{path::PathBuf, sync::Mutex};

// The embedded VM enforces a real wall-clock deadline even in debug mode.
// Avoid competing for that deadline across these long integration tests.
static SCRIPT_TEST: Mutex<()> = Mutex::new(());

fn project(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

#[test]
fn assertion_failure_keeps_the_physical_regression_and_temporal_window() -> Result<()> {
    let _guard = SCRIPT_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let root = project("courtyard");
    let mut scenario = crate::load(&root, "complete_run")?;
    let wide = case(&root, &scenario, false)?;
    assert_eq!(wide["classification"], "pass", "{wide}");
    assert_eq!(wide["victory"], true);
    scenario.fixture = "narrow_gate".into();
    scenario.id = "regression_gate".into();
    let blocked = case(&root, &scenario, false)?;
    assert_eq!(blocked["classification"], "failure", "{blocked}");
    assert_eq!(blocked["code"], "E_PASSAGE_BLOCKED");
    assert_eq!(
        blocked["assertion"],
        "assertions[2].event_count.gate_crossed"
    );
    assert_eq!(blocked["input_hash"], wide["input_hash"]);
    assert_ne!(blocked["revision"], wide["revision"]);
    let reduced = reduce(&root, &scenario, false, 5)?;
    assert_eq!(reduced["assertion"], blocked["assertion"]);
    assert_eq!(reduced["ticks"], 245);
    assert_eq!(reduced["original_ticks"], 360);
    assert_eq!(reduced["retested"], true);
    assert!(reduced["trials"].as_u64().unwrap() <= 5);
    let d = &reduced["diagnosis"];
    assert_eq!(d["passage_blocked"], true);
    assert_eq!(d["gate_open"], true);
    assert_eq!(d["gate_ticks"], 60);
    assert_eq!(d["crossed"], false);
    assert!((126..=245).contains(&d["first_gate_contact"]["tick"].as_u64().unwrap()));
    let frames: Vec<InputFrame> = serde_json::from_value(reduced["frames"].clone())?;
    let mut game = Game::open(&root, &scenario.fixture, scenario.seed)?;
    for f in &frames {
        game.step(f)?;
    }
    assert_eq!(game.sim.digest(), reduced["digest"]);
    assert_eq!(frames, scenario.frames()?[..245]);
    println!(
        "regression {} -> {} ticks at {}, first contact {}, trials {}",
        reduced["original_ticks"],
        reduced["ticks"],
        reduced["assertion"],
        d["first_gate_contact"],
        reduced["trials"]
    );
    Ok(())
}

#[test]
fn expected_block_and_waiting_for_denial_pass() -> Result<()> {
    let _guard = SCRIPT_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let root = project("courtyard");
    let negative = crate::load(&root, "narrow_gate")?;
    let report = case(&root, &negative, false)?;
    assert_eq!(report["classification"], "pass", "{report}");
    assert_eq!(report["diagnosis"]["passage_blocked"], true);
    assert_eq!(report["diagnosis"]["loop"]["suspected"], true);
    let locked = crate::load(&root, "locked_gate")?;
    let denied = case(&root, &locked, false)?;
    assert_eq!(denied["classification"], "pass", "{denied}");
    assert_eq!(denied["diagnosis"]["loop"]["ticks"], 0);
    assert!(
        reduce(&root, &locked, false, 5)
            .unwrap_err()
            .to_string()
            .starts_with("E_QA_NO_FAILURE")
    );
    Ok(())
}

#[test]
fn block_deletion_removes_idle_prefix_and_preserves_the_failing_action() -> Result<()> {
    let _guard = SCRIPT_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let root = project("courtyard");
    let mut s = crate::load(&root, "locked_gate")?;
    s.assertions.truncate(1);
    let Assertion::EventCount { equals, .. } = &mut s.assertions[0] else {
        unreachable!()
    };
    *equals = 0;
    let report = reduce(&root, &s, false, 25)?;
    assert_eq!(report["classification"], "failure");
    assert_eq!(report["code"], "E_ASSERTION");
    assert_eq!(report["retained_ticks"], json!([10]), "{report}");
    assert_eq!(report["frames"][0]["held"], json!(["interact"]));
    let bounded = reduce(&root, &s, false, 0)?;
    assert_eq!(bounded["trials"], 0);
    assert_eq!(bounded["ticks"], s.max_ticks);
    assert_eq!(bounded["budget_exhausted"], true);
    assert_eq!(bounded["retested"], true);
    Ok(())
}

#[test]
fn mutation_is_bounded_deterministic_and_distinguishes_a_loss_from_a_loop() -> Result<()> {
    let _guard = SCRIPT_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let root = project("courtyard");
    let mut s = crate::load(&root, "complete_run")?;
    let mut missed = None;
    let mut drift = None;
    for seed in 0..64 {
        s.seed = seed;
        let (frames, edits) = inputs(&s, true)?;
        assert!((1..=6).contains(&edits.len()));
        assert_eq!((frames, edits.clone()), inputs(&s, true)?);
        if edits[0]["action"] == "interact" {
            if edits[0]["tick"] == 322 {
                missed = Some(seed);
            }
        } else {
            drift = Some(seed);
            for e in edits {
                assert!(
                    (e["before"].as_f64().unwrap() - e["after"].as_f64().unwrap()).abs()
                        <= 0.080001
                );
            }
        }
    }
    s.seed = missed.expect("seed dropping the last interaction");
    let loss = case(&root, &s, true)?;
    assert_eq!(loss["victory"], false);
    assert_eq!(loss["classification"], "legitimate_loss", "{loss}");
    assert_eq!(loss, case(&root, &s, true)?);
    s.fixture = "narrow_gate".into();
    s.seed = drift.unwrap();
    let suspect = case(&root, &s, true)?;
    assert_eq!(suspect["classification"], "suspected_block", "{suspect}");
    assert_eq!(suspect["diagnosis"]["loop"]["suspected"], true);
    Ok(())
}

#[test]
fn non_finite_motion_inventory_and_regression_are_invariants() {
    let mut p = Progress::default();
    let previous = Flags::default();
    p.position[2] = f32::NAN;
    assert_eq!(invariant(&p, &previous, false), Some("finite_motion"));
    p.position[2] = 0.;
    p.items.insert("coin".into(), 1_000_001);
    assert_eq!(invariant(&p, &previous, false), Some("inventory_bounds"));
    p.items.clear();
    p.inventory.key = 2;
    assert_eq!(invariant(&p, &previous, true), Some("shrine.inventory"));
    p.inventory.key = 0;
    p.flags.victory = true;
    assert_eq!(invariant(&p, &previous, true), Some("shrine.order"));
    p.flags.victory = false;
    p.events.push("gate_opened".into());
    assert_eq!(
        invariant(&p, &previous, true),
        Some("shrine.single_transition")
    );
}

#[test]
fn custom_game_does_not_inherit_the_shrine_quest() -> Result<()> {
    let _guard = SCRIPT_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let root = project("lanterns");
    let s = crate::load(&root, "complete_run")?;
    let report = case(&root, &s, false)?;
    assert_eq!(report["classification"], "pass", "{report}");
    assert_eq!(report["victory"], true);
    Ok(())
}
