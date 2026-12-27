//! §7.2 C. Freeze one input stream, compare every committed state with a
//! continuous run and perform a real save / drop / load at each cadence.
use anyhow::{Context, Result, ensure};
use glam::{Vec3, Vec3Swizzles};
use ronin_core::{FixedClock, InputFrame, digest};
use ronin_game::{Game, save};
use ronin_testkit::Scenario;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

/// Run lengths are relative to the saved tick. First retry the altar,
/// release, walk back 3 m, advance into the chest and retry it twice.
fn return_inputs() -> (Vec<InputFrame>, Vec<Value>) {
    let mut frames = Vec::new();
    let mut runs = Vec::new();
    for (ticks, movement, interact) in [
        (1, [0., 0.], true),
        (1, [0., 0.], false),
        (60, [-1., 0.], false),
        (12, [0., 1.], false),
        (1, [0., 1.], true),
        (1, [0., 1.], false),
        (1, [0., 1.], true),
        (5, [0., 0.], false),
    ] {
        let mut input = InputFrame {
            movement,
            ..Default::default()
        };
        if interact {
            input.held.insert("interact".into());
        }
        runs.push(json!({"ticks":ticks,"input":input}));
        frames.extend(std::iter::repeat_n(input, ticks));
    }
    (frames, runs)
}

/// The interaction selector excludes consumed objects. Prove the second
/// attempt independently by checking geometry as well as the script event.
fn attempted(game: &Game, name: &str) -> Result<Value> {
    let feet = Vec3::from(game.state.position);
    let at = Vec3::from(game.position(name)?);
    let distance = feet.xz().distance(at.xz());
    let range = game.world().component(&name.into(), "Interaction")?["range_m"]
        .as_f64()
        .context("E_REGRESSION_C: missing interaction range")? as f32;
    let chest = name == "reward_chest";
    let aim = at + Vec3::Y * if chest { 0.42 } else { 1. };
    let visible = game
        .level
        .visible((feet + Vec3::Y * 1.2).to_array(), aim.to_array(), name)?;
    let touching = game
        .state
        .contacts
        .iter()
        .any(|part| part.starts_with("reward_chest/"));
    ensure!(
        game.state.grounded
            && distance <= range
            && (at.y - feet.y).abs() <= 1.8
            && visible
            && (!chest || touching),
        "E_REGRESSION_C: no physical approach to {name} at tick {}, feet {feet}, contacts {:?}",
        game.tick(),
        game.state.contacts
    );
    ensure!(
        game.state.events == ["interaction_denied"]
            && game.state.target.as_deref().is_none_or(|id| id == name),
        "E_REGRESSION_C: invalid interaction outcome at tick {}: {:?}",
        game.tick(),
        game.state.events
    );
    Ok(
        json!({"tick":game.tick(),"near":name,"selected_target":game.state.target,
        "position_m":feet.to_array(),"entity_position_m":at.to_array(),"distance_m":distance,
        "range_m":range,"line_of_sight":visible,"contacts":game.state.contacts,
        "events":game.state.events,"inventory":game.state.inventory,"victory":game.state.flags.victory}),
    )
}

const IRREGULAR_MS: [u64; 5] = [7, 24, 190, 3, 42];

/// A fixed frequency or a repeated burst including a missed presentation.
/// Derive timestamps from the frame index, avoiding a rounded frame period.
#[derive(Clone, Copy)]
enum Cadence {
    Hz(u64),
    Irregular,
}

impl Cadence {
    fn delta(self, frame: u64) -> u64 {
        match self {
            Self::Hz(hz) => {
                let time = |f: u64| (f * 1_000_000_000).div_ceil(hz);
                time(frame + 1) - time(frame)
            }
            Self::Irregular => IRREGULAR_MS[frame as usize % IRREGULAR_MS.len()] * 1_000_000,
        }
    }
}

/// Exercise the same accumulator and catch-up cap as the window loop. Clamp
/// elapsed time at the end of the input stream, then drain any remaining debt.
fn drive(
    game: &mut Game,
    cadence: Cadence,
    inputs: &[InputFrame],
    reference: &[Value],
    mut observe: impl FnMut(&Game, &InputFrame) -> Result<()>,
) -> Result<Value> {
    let mut clock = FixedClock::default();
    let start = game.tick();
    clock.step(start)?;
    ensure!(
        clock.hz() == game.project.tick_hz,
        "E_REGRESSION_C: tick rate"
    );
    let mut remaining = (inputs.len() as u64 * 1_000_000_000).div_ceil(u64::from(clock.hz()));
    let (mut frames, mut idle, mut peak, mut lag) = (0, 0, 0, 0);
    while remaining > 0 || clock.lag_ticks() > 0 {
        let elapsed = cadence.delta(frames).min(remaining);
        remaining -= elapsed;
        let next = clock.advance(Duration::from_nanos(elapsed))?;
        frames += 1;
        idle += u64::from(next.ticks == 0);
        peak = peak.max(next.ticks);
        lag = lag.max(next.lag_ticks);
        for _ in 0..next.ticks {
            let input = inputs
                .get((game.tick() - start) as usize)
                .context("E_REGRESSION_C: tick overrun")?;
            game.step(input)?;
            ensure!(
                reference.get(game.tick() as usize - 1) == Some(&game.snapshot()),
                "E_REGRESSION_C: cadence or reload diverged at tick {}",
                game.tick()
            );
            observe(game, input)?;
        }
    }
    ensure!(
        clock.tick() == game.tick() && game.tick() == start + inputs.len() as u64,
        "E_REGRESSION_C: accumulator lost ticks"
    );
    Ok(
        json!({"frames":frames,"ticks":game.tick()-start,"idle_frames":idle,
        "peak_ticks_per_frame":peak,"peak_lag_ticks":lag,"digest":game.sim.digest()}),
    )
}

pub fn verify(root: &Path, scenario: &Scenario) -> Result<Value> {
    let inputs = scenario.frames()?;
    let (after, runs) = return_inputs();
    let open = || Game::open(root, &scenario.fixture, scenario.seed);
    let mut game = open()?;
    let width = game.level.width();
    ensure!(
        (width - 0.90).abs() <= 1e-5,
        "E_REGRESSION_C: expected corrected opening, got {width}"
    );
    // A separate continuous reference catches faults shared by all reloads.
    let mut reference = Vec::with_capacity(inputs.len() + after.len());
    for input in &inputs {
        game.step(input)?;
        reference.push(game.snapshot());
    }
    let outcome = scenario.evaluate(&reference)?;
    let saved = game.state.clone();
    ensure!(
        outcome["ok"] == true
            && saved.flags.victory
            && saved.flags.chest_open
            && saved.inventory.key == 0
            && saved.inventory.seal == 0,
        "E_REGRESSION_C: delivery failed"
    );
    let mut milestones = Vec::new();
    for (event, target, seal) in [
        ("seal_collected", "reward_chest", 1),
        ("victory", "altar", 0),
    ] {
        let hits = reference
            .iter()
            .filter(|s| {
                s["events"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|e| e == event))
            })
            .collect::<Vec<_>>();
        ensure!(
            hits.len() == 1 && hits[0]["target"] == target && hits[0]["inventory"]["seal"] == seal,
            "E_REGRESSION_C: expected one {event} at {target}"
        );
        milestones.push(json!({"event":event,"tick":hits[0]["tick"],"target":target,"seal":seal}));
    }
    for input in &after {
        game.step(input)?;
        reference.push(game.snapshot());
    }
    let final_digest = game.sim.digest().to_owned();
    drop(game);

    let mut trials = Vec::new();
    let mut attempts = Vec::new();
    let mut evidence = Value::Null;
    for cadence in [
        Cadence::Hz(30),
        Cadence::Hz(60),
        Cadence::Hz(144),
        Cadence::Irregular,
    ] {
        let mut game = open()?;
        let before = drive(&mut game, cadence, &inputs, &reference, |_, _| Ok(()))?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("after-delivery.json");
        let written = save::write(&game, &path)?;
        let expected = game.snapshot();
        drop(game);
        let (mut game, loaded) = save::read_with_report(root, &path)?;
        ensure!(
            loaded["recovered"] == false
                && expected == game.snapshot()
                && game.sim.presentation().is_empty(),
            "E_REGRESSION_C: save did not restore the delivered state"
        );
        let mut tried = Vec::new();
        let resumed = drive(&mut game, cadence, &after, &reference, |g, input| {
            ensure!(
                g.state.flags == saved.flags
                    && g.state.inventory == saved.inventory
                    && g.state.items == saved.items
                    && (input.held.contains("interact") || g.state.events.is_empty()),
                "E_REGRESSION_C: progression repeated at tick {}",
                g.tick()
            );
            if input.held.contains("interact") {
                let target = if tried.is_empty() {
                    "altar"
                } else {
                    "reward_chest"
                };
                tried.push(attempted(g, target)?);
            }
            Ok(())
        })?;
        ensure!(
            tried.len() == 3 && game.sim.digest() == final_digest,
            "E_REGRESSION_C: return incomplete"
        );
        if trials.is_empty() {
            attempts = tried;
            evidence = json!({"write":written,"load":loaded,"digest":expected["digest"],
                "inventory":saved.inventory,"position_m":saved.position,"victory":saved.flags.victory});
        } else {
            ensure!(
                attempts == tried,
                "E_REGRESSION_C: inconsistent replay after return"
            );
        }
        let hz = match cadence {
            Cadence::Hz(hz) => Some(hz),
            Cadence::Irregular => None,
        };
        trials.push(json!({"presentation_hz":hz,"before_save":before,"after_load":resumed}));
    }
    Ok(
        json!({"ok":true,"fixture":scenario.fixture,"seed":scenario.seed,"clear_width_m":width,
        "input_hash":digest(&inputs)?,"return_input_hash":digest(&after)?,"return_runs":runs,
        "milestones":milestones,"save":evidence,"attempts":attempts,"cadences":trials,
        "irregular_frame_ms":IRREGULAR_MS,"verified_ticks":reference.len(),
        "trajectory_hash":digest(&reference)?,"digest":final_digest}),
    )
}

#[test]
fn post_delivery_round_trip_has_one_reward_across_cadences() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/courtyard");
    let mut scenario = ronin_testkit::load(&root, "complete_run")?;
    let report = verify(&root, &scenario)?;
    assert_eq!(report["input_hash"], scenario.input_hash()?);
    assert_eq!(report["attempts"][1]["near"], "reward_chest");
    assert!(
        report["cadences"][2]["before_save"]["idle_frames"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        report["cadences"][3]["before_save"]["peak_lag_ticks"]
            .as_u64()
            .unwrap()
            > 0
    );
    scenario.fixture = "narrow_gate".into();
    assert!(
        verify(&root, &scenario)
            .unwrap_err()
            .to_string()
            .contains("expected corrected opening")
    );
    Ok(())
}
