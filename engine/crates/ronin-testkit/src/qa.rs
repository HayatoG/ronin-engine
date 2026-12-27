//! CPU-only QA. Every trial builds an isolated game and applies ordinary input
//! frames. Ticks, reports and mutations are independent of worker ordering.
use crate::{Assertion, Scenario};
use anyhow::{Context, Result, ensure};
use ronin_core::{InputFrame, SeededRng, digest};
use ronin_game::{Flags, Game, Progress};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

mod reduce;
pub use reduce::reduce;
#[cfg(test)]
mod tests;

/// Six frames at most. A one-frame lapse can miss an interaction or postpone
/// a held press. Otherwise drift by at most 0.08 on one movement axis.
fn inputs(scenario: &Scenario, mutate: bool) -> Result<(Vec<InputFrame>, Vec<Value>)> {
    let mut frames = scenario.frames()?;
    let mut edits = Vec::new();
    if !mutate {
        return Ok((frames, edits));
    }
    let mut rng = SeededRng::new(scenario.seed, "qa.input.v1");
    let presses: Vec<_> = frames
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            (f.held.contains("interact") && (i == 0 || !frames[i - 1].held.contains("interact")))
                .then_some(i)
        })
        .collect();
    if !presses.is_empty() && rng.next_u64().is_multiple_of(4) {
        let i = presses[(rng.next_u64() % presses.len() as u64) as usize];
        frames[i].held.remove("interact");
        edits.push(json!({"tick":i+1,"action":"interact","before":1,"after":0}));
    } else {
        let start = (rng.next_u64() % frames.len() as u64) as usize;
        let count = (1 + rng.next_u64() % 6) as usize;
        let axis = (rng.next_u64() % 2) as usize;
        let sign = if rng.next_u64() & 1 == 0 { 1.0 } else { -1.0 };
        let offset = sign * (1 + rng.next_u64() % 8) as f32 * 0.01;
        for (i, frame) in frames.iter_mut().enumerate().skip(start).take(count) {
            let old = frame.movement[axis];
            let new = if (old + offset).abs() > 1. {
                old - offset
            } else {
                old + offset
            };
            frame.movement[axis] = new;
            frame.validate()?;
            edits.push(
                json!({"tick":i+1,"action":(["move_x","move_y"][axis]),"before":old,"after":new}),
            );
        }
    }
    Ok((frames, edits))
}

fn invariant(current: &Progress, prev: &Flags, shrine: bool) -> Option<&'static str> {
    let p = current;
    if p.position
        .iter()
        .chain([&p.yaw, &p.pitch, &p.vertical_velocity])
        .any(|x| !x.is_finite())
    {
        return Some("finite_motion");
    }
    if p.items
        .values()
        .chain([&p.inventory.key, &p.inventory.seal])
        .any(|n| *n > 1_000_000)
    {
        return Some("inventory_bounds");
    }
    if p.gate_ticks > 60 || p.lid_ticks > 60 {
        return Some("animation_bounds");
    }
    if !shrine {
        return None;
    }
    // These single-use items and ordering constraints belong to the shrine.
    // Other projects can define their own progression and repeatable rewards.
    let f = &p.flags;
    if (f.gate_open && !f.key_taken)
        || (f.crossed && !f.gate_open)
        || (f.chest_open && !f.crossed)
        || (f.victory && !f.chest_open)
    {
        return Some("shrine.order");
    }
    if p.inventory.key != u32::from(f.key_taken && !f.gate_open)
        || p.inventory.seal != u32::from(f.chest_open && !f.victory)
    {
        return Some("shrine.inventory");
    }
    for (before, after, event) in [
        (prev.key_taken, f.key_taken, "key_collected"),
        (prev.gate_open, f.gate_open, "gate_opened"),
        (prev.crossed, f.crossed, "gate_crossed"),
        (prev.chest_open, f.chest_open, "seal_collected"),
        (prev.victory, f.victory, "victory"),
    ] {
        if before && !after {
            return Some("shrine.progress_reversed");
        }
        if p.events.iter().filter(|v| *v == event).count() != usize::from(after && !before) {
            return Some("shrine.single_transition");
        }
    }
    None
}

const STALL_TICKS: u64 = 30;

#[derive(Default)]
struct Observer {
    cells: BTreeSet<[i32; 3]>,
    repeated: u64,
    longest: u64,
    repeated_at: u64,
    last_progress: u64,
    first_gate_contact: Option<Value>,
}

impl Observer {
    fn update(
        &mut self,
        game: &Game,
        input: &InputFrame,
        previous: Option<&Value>,
        sample: &Value,
    ) {
        let p = &game.state;
        if self.first_gate_contact.is_none()
            && p.flags.gate_open
            && p.gate_ticks == 60
            && let Some(part) = p.contacts.iter().find(|id| id.starts_with("gate_frame/"))
        {
            self.first_gate_contact =
                Some(json!({"tick":game.tick(),"part":part,"position":p.position}));
        }
        let progress = previous.is_some_and(|before| {
            [
                "flags",
                "inventory",
                "items",
                "custom_flags",
                "objective",
                "gate_ticks",
                "lid_ticks",
            ]
            .iter()
            .any(|&key| before[key] != sample[key])
        });
        if progress {
            self.last_progress = game.tick();
        }
        // Ignore deliberate waits and scripted delays. A moving player that
        // revisits only known 5 cm cells for half a second merits inspection.
        if progress || p.flags.victory || input.movement.iter().all(|x| x.abs() < 0.2) {
            self.cells.clear();
            self.repeated = 0;
            return;
        }
        if self
            .cells
            .insert(p.position.map(|x| (20. * x).round() as i32))
        {
            self.repeated = 0;
        } else {
            self.repeated += 1;
            if self.repeated > self.longest {
                self.longest = self.repeated;
                self.repeated_at = game.tick();
            }
        }
    }
}

fn assertion_key(index: usize, row: &Value) -> String {
    let kind = row["kind"].as_str().unwrap_or("unknown");
    let target = row["name"]
        .as_str()
        .or_else(|| row["entity"].as_str())
        .unwrap_or("unknown");
    format!("assertions[{index}].{kind}.{target}")
}

fn step_code(e: &anyhow::Error) -> String {
    e.chain()
        .find_map(|cause| {
            let message = cause.to_string();
            let code = message.split([':', ' ']).next()?;
            (code.starts_with("E_")
                && code
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
            .then(|| code.to_string())
        })
        .unwrap_or_else(|| "E_GAME_STEP".to_string())
}

struct Trial {
    report: Value,
    // All expectations must keep their outcome during minimisation. In
    // particular, no earlier failure can replace the one under investigation.
    observations: Vec<Value>,
}

fn trial(
    mut game: Game,
    scenario: &Scenario,
    frames: &[InputFrame],
    mutate: bool,
) -> Result<Trial> {
    ensure!(
        !frames.is_empty() && frames.len() <= scenario.max_ticks as usize,
        "E_LIMIT: QA frames"
    );
    let width = game.level.width();
    let shrine = game.project.scene == "courtyard"
        && ["player", "gate_frame", "reward_chest", "altar"]
            .iter()
            .all(|id| game.world().contains(&(*id).into()));
    let mut timeline = Vec::with_capacity(frames.len());
    let mut observer = Observer::default();
    let mut defect = None;
    for (i, frame) in frames.iter().enumerate() {
        let previous = game.state.flags.clone();
        if let Err(err) = game.step(frame) {
            let code = step_code(&err);
            defect = Some((
                format!("step.{code}"),
                code,
                json!({"tick":i+1,"reason":err.to_string().chars().take(500).collect::<String>()}),
            ));
            break;
        }
        let p = &game.state;
        if let Some(name) = invariant(p, &previous, shrine) {
            defect = Some((
                format!("invariant.{name}"),
                "E_INVARIANT".to_string(),
                json!({"tick":i+1,"reason":name}),
            ));
            break;
        }
        let sample = json!({"tick":game.tick(),"position":p.position,"contacts":p.contacts,"events":p.events,
            "flags":p.flags,"inventory":p.inventory,"items":p.items,"custom_flags":p.custom_flags,
            "objective":p.objective,"gate_ticks":p.gate_ticks,"lid_ticks":p.lid_ticks});
        observer.update(&game, frame, timeline.last(), &sample);
        timeline.push(sample);
    }
    let mut observations = vec![];
    let mut failed = None;
    if defect.is_none() {
        // The stream is already expanded. Evaluate the original assertions at
        // their original absolute ticks on this candidate's actual timeline.
        let mut oracle = scenario.clone();
        oracle.inputs.clear();
        oracle.max_ticks = frames.len() as u64;
        let evaluation = oracle.evaluate(&timeline)?;
        for (i, row) in evaluation["assertions"]
            .as_array()
            .context("E_ASSERTION: no rows")?
            .iter()
            .enumerate()
        {
            if failed.is_none() && row["ok"] == false {
                failed = Some((assertion_key(i, row), row.clone()));
            }
            observations.push(row["actual"].clone());
        }
    }
    let f = &game.state.flags;
    let blocked = f.gate_open
        && !f.crossed
        && width > 0.
        && width < 0.74
        && observer.first_gate_contact.is_some();
    let repeated = observer.longest >= STALL_TICKS
        && observer.repeated_at >= observer.last_progress
        && !f.victory;
    let negative = scenario.assertions.iter().any(|a| {
        matches!(a,
        Assertion::FlagAtEnd{name,equals:false}|Assertion::FlagThroughout{name,equals:false}
        if name=="victory" || name=="crossed" || name=="gate_open")
    });
    let mut assertion = None;
    let (classification, code) = if let Some((name, code, _)) = &defect {
        assertion = Some(name.as_str());
        ("failure", code.as_str())
    } else if let Some((name, _)) = &failed
        && !mutate
    {
        assertion = Some(name.as_str());
        (
            "failure",
            if blocked {
                "E_PASSAGE_BLOCKED"
            } else {
                "E_ASSERTION"
            },
        )
    } else if repeated && (mutate || !negative) {
        ("suspected_block", "E_SUSPECTED_BLOCK")
    } else if failed.is_some() {
        ("legitimate_loss", "LEGITIMATE_LOSS")
    } else {
        ("pass", "OK")
    };
    let diagnosis = json!({
        "clear_width_m":width,"required_width_m":0.74,"capsule_radius_m":0.35,"margin_per_side_m":0.02,
        "gate_open":f.gate_open,"gate_ticks":game.state.gate_ticks,"crossed":f.crossed,"victory":f.victory,
        "passage_blocked":blocked,"first_gate_contact":observer.first_gate_contact,
        "position":game.state.position,"inventory":game.state.inventory,
        "last_progress_tick":observer.last_progress,
        "loop":{"suspected":repeated,"threshold":STALL_TICKS,"ticks":observer.longest,
            "from_tick":(observer.longest>0).then(||observer.repeated_at+1-observer.longest),"to_tick":observer.repeated_at},
        "first_failed":failed.as_ref().map(|(_,row)|row),"invariant":defect.as_ref().map(|(_,_,details)|details)
    });
    let report = json!({"classification":classification,"code":code,"seed":scenario.seed,
        "scenario":scenario.id,"fixture":scenario.fixture,"revision":game.scene_revision,
        "project_revision":game.project.revision,"assertion":assertion,
        "digest":game.sim.digest(),"input_hash":digest(&frames)?,"ticks":game.tick(),
        "victory":f.victory,"diagnosis":diagnosis,"mutate":mutate});
    Ok(Trial {
        report,
        observations,
    })
}

pub fn case(root: &Path, scenario: &Scenario, mutate: bool) -> Result<Value> {
    let (frames, edits) = inputs(scenario, mutate)?;
    let game = Game::open(root, &scenario.fixture, scenario.seed)?;
    let mut report = trial(game, scenario, &frames, mutate)?.report;
    report["mutations"] = json!(edits);
    Ok(report)
}
