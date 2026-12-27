use super::*;

fn minimum_ticks(scenario: &Scenario) -> usize {
    scenario
        .assertions
        .iter()
        .map(|a| match a {
            Assertion::FlagAtTick { tick, .. } => *tick,
            Assertion::EventCount {
                from_tick, to_tick, ..
            }
            | Assertion::ContactSeen {
                from_tick, to_tick, ..
            } => to_tick.or(*from_tick).unwrap_or(1),
            _ => 1,
        })
        .max()
        .unwrap_or(1) as usize
}

fn equivalent(a: &Trial, b: &Trial) -> bool {
    let (x, y) = (&a.report, &b.report);
    let (dx, dy) = (&x["diagnosis"], &y["diagnosis"]);
    x["classification"] == y["classification"]
        && x["assertion"] == y["assertion"]
        && x["code"] == y["code"]
        && a.observations == b.observations
        && dx["passage_blocked"] == dy["passage_blocked"]
        && dx["gate_open"] == dy["gate_open"]
        && dx["crossed"] == dy["crossed"]
        && dx["first_gate_contact"]["part"] == dy["first_gate_contact"]["part"]
}

/// Bounded deletion search. Retain absolute assertion windows, the observed
/// outcomes and physical evidence. Budget counts candidate simulations only;
/// the original trial and one independent confirmation are always executed.
pub fn reduce(root: &Path, scenario: &Scenario, mutate: bool, max_trials: usize) -> Result<Value> {
    let (mut frames, edits) = inputs(scenario, mutate)?;
    let project = ronin_project::load_runtime(root)?;
    let fresh = || Game::from_project(root, project.clone(), &scenario.fixture, scenario.seed);
    let mut best = trial(fresh()?, scenario, &frames, mutate)?;
    ensure!(
        matches!(
            best.report["classification"].as_str(),
            Some("failure" | "suspected_block")
        ),
        "E_QA_NO_FAILURE: reduction requires a failure or suspected block"
    );
    let original_hash = best.report["input_hash"].clone();
    let floor = minimum_ticks(scenario);
    let mut trials = 0;
    let mut block = frames.len().div_ceil(2).min(frames.len() - floor);
    let mut kept = (1..=frames.len()).collect::<Vec<_>>();
    while trials < max_trials && block > 0 {
        let mut accepted = false;
        // Prefer trimming the suffix. Also try interior and leading blocks;
        // later actions move earlier naturally, without rescaling the clock.
        for end in (1..=frames.len()).rev().step_by(block) {
            let start = end.saturating_sub(block);
            let mut candidate = frames.clone();
            candidate.drain(start..end);
            let next = trial(fresh()?, scenario, &candidate, mutate)?;
            trials += 1;
            ensure!(
                next.report["revision"] == best.report["revision"],
                "E_QA_REVISION: scene changed during reduction"
            );
            if equivalent(&best, &next) {
                kept.drain(start..end);
                best = next;
                frames = candidate;
                accepted = true;
                break;
            }
            if trials == max_trials {
                break;
            }
        }
        if !accepted {
            block /= 2;
        }
        block = block.min(frames.len() - floor);
    }
    let game = Game::open(root, &scenario.fixture, scenario.seed)?;
    let confirmation = trial(game, scenario, &frames, mutate)?;
    ensure!(
        confirmation.report == best.report && equivalent(&best, &confirmation),
        "E_QA_REPRODUCE: reduced case did not reproduce"
    );
    let mut report = confirmation.report;
    if report["assertion"].is_null() {
        report["assertion"] = json!("qa.repeated_state");
    }
    report["frames"] = serde_json::to_value(&frames)?;
    report["ticks"] = json!(frames.len());
    report["original_ticks"] = json!(scenario.max_ticks);
    report["original_input_hash"] = original_hash;
    report["original_mutations"] = json!(edits);
    report["retained_ticks"] = json!(kept);
    report["minimum_timeline_ticks"] = json!(floor);
    report["trials"] = json!(trials);
    report["max_trials"] = json!(max_trials);
    report["retested"] = json!(true);
    report["budget_exhausted"] = json!(trials == max_trials && block > 0);
    Ok(report)
}
