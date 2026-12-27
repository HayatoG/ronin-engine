//! Small, device-independent workload for exercising the fixed step.
use super::*;
use glam::{Quat, Vec3};

pub(super) fn run(phase: Phase, ctx: &mut TickContext<'_>) -> Result<()> {
    let player = EntityId::from("player");
    match phase {
        Phase::Input => {
            let edges = ctx.edges;
            for name in &edges.pressed {
                ctx.emit(0, player.clone(), "pressed", json!(name))?;
            }
            for name in &edges.released {
                ctx.emit(0, player.clone(), "released", json!(name))?;
            }
        }
        Phase::PrePhysics => {
            if ctx.events().iter().any(|e| e.name == "interaction_ready") {
                let tick = ctx.tick;
                ctx.scripts()["ready_at"] = json!(tick);
            }
            if ctx.edges.pressed.contains("interact") {
                let sample = ctx.random("interaction")?;
                ctx.scripts()["last_interaction"] = json!(sample);
                ctx.schedule(
                    6,
                    0,
                    player,
                    Work::Timer {
                        name: "interaction_ready".into(),
                        data: Value::Null,
                    },
                )?;
            }
        }
        Phase::Physics => {
            // +Y up, forward is -Z, positive yaw input turns right. Movement
            // axes specify a direction and speed fraction, capped at 3 m/s.
            let [x, y] = ctx.input.movement;
            if x == 0. && y == 0. && ctx.input.look[0] == 0. {
                return Ok(());
            }
            let mut t = ctx.transform(&player)?;
            let dir = Vec3::new(x, 0., -y).clamp_length_max(1.);
            let yaw = Quat::from_rotation_y(-ctx.input.look[0]);
            let q = (yaw * Quat::from_array(t.rotation_xyzw)).normalize();
            t.translation = (Vec3::from(t.translation) + q * dir * (3. * DT_SECONDS)).to_array();
            t.rotation_xyzw = q.to_array();
            ctx.queue(Command::SetTransform(player, t))?;
        }
        _ => {}
    }
    Ok(())
}

fn workload(tick: Tick) -> InputFrame {
    let movement = match ((tick - 1) / 90) % 4 {
        0 => [0., 1.],
        1 => [1., 0.],
        2 => [0., -1.],
        _ => [-1., 0.],
    };
    let mut frame = InputFrame {
        movement,
        ..InputFrame::default()
    };
    if (tick - 1) % 120 < 5 {
        frame.held.insert("interact".into());
    }
    if tick.is_multiple_of(180) {
        frame.look[0] = 0.01;
    }
    frame
}

fn different_field(left: &Value, right: &Value, path: String) -> Option<(String, Value, Value)> {
    if left == right {
        return None;
    }
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            let keys = a
                .keys()
                .chain(b.keys())
                .collect::<std::collections::BTreeSet<_>>();
            for key in keys {
                let name = key.replace('~', "~0").replace('/', "~1");
                let child = format!("{path}/{name}");
                if !a.contains_key(key) || !b.contains_key(key) {
                    return Some((child, left[key].clone(), right[key].clone()));
                }
                if let Some(field) = different_field(&left[key], &right[key], child) {
                    return Some(field);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for i in 0..a.len().max(b.len()) {
                let child = format!("{path}/{i}");
                if i == a.len() || i == b.len() {
                    return Some((child, left[i].clone(), right[i].clone()));
                }
                if let Some(field) = different_field(&left[i], &right[i], child) {
                    return Some(field);
                }
            }
        }
        _ => {}
    }
    Some((path, left.clone(), right.clone()))
}

/// Compare simulations at the same point in their input stream. Rendering,
/// instrumentation and pause state are omitted from the divergence report.
pub fn divergence(expected: &Simulation, actual: &Simulation) -> Option<Value> {
    if expected.digest() == actual.digest() {
        return None;
    }
    let projection = |sim: &Simulation| {
        let mut entities = serde_json::Map::new();
        let world = sim.world().authoritative();
        if let Some(items) = world["entities"].as_array() {
            for row in items {
                if let Some(id) = row["id"].as_str() {
                    entities.insert(id.into(), row.clone());
                }
            }
        }
        json!({"entities":entities,"state":sim.state,"tick":sim.tick()})
    };
    let (path, a, b) = different_field(&projection(expected), &projection(actual), String::new())
        .unwrap_or_else(|| {
            (
                "/digest".into(),
                json!(expected.digest()),
                json!(actual.digest()),
            )
        });
    let entity = path
        .strip_prefix("/entities/")
        .and_then(|s| s.split('/').next())
        .map(|s| s.replace("~1", "/").replace("~0", "~"));
    Some(json!({"tick":actual.tick(),"entity":entity,"path":path,"expected":a,"actual":b}))
}

/// R04 compares every intermediate digest. A deliberately altered input in a
/// separate run must first diverge on the modified tick, in player movement.
pub fn verify_determinism() -> Result<Value> {
    const RUNS: usize = 10;
    const TICKS: Tick = 3600;
    const CHANGE: Tick = 184;
    const SEED: u64 = 48291;
    let mut baseline = Vec::with_capacity(TICKS as usize);
    let mut alternative = Simulation::new(SEED)?;
    let mut observed = None;
    for run in 0..RUNS {
        let mut sim = Simulation::new(SEED)?;
        for tick in 1..=TICKS {
            let mut input = workload(tick);
            sim.step(&input)?;
            if run == 0 {
                baseline.push(sim.digest().to_owned());
                if tick <= CHANGE {
                    if tick == CHANGE {
                        input.movement[0] = 1.;
                    }
                    alternative.step(&input)?;
                    if observed.is_none() {
                        observed = divergence(&sim, &alternative);
                    }
                }
            } else if baseline[(tick - 1) as usize] != sim.digest() {
                let mut expected = Simulation::new(SEED)?;
                for t in 1..=tick {
                    expected.step(&workload(t))?;
                }
                anyhow::bail!(
                    "E_DETERMINISM: run {} tick {tick}, expected digest {}, found {}, difference {}",
                    run + 1,
                    baseline[(tick - 1) as usize],
                    sim.digest(),
                    json!(divergence(&expected, &sim))
                );
            }
        }
    }
    let difference =
        observed.context("E_DETERMINISM: changed movement did not alter the digest")?;
    ensure!(
        difference["tick"] == CHANGE
            && difference["entity"] == "player"
            && difference["path"] == "/entities/player/transform/translation/0",
        "E_DETERMINISM: unexpected difference {difference}"
    );
    Ok(
        json!({"ok":true,"runs":RUNS,"ticks":TICKS,"seed":SEED,"digest":baseline.last(),
        "first_divergent_tick":difference["tick"],"divergence":difference,"order":ORDER,
        "same_environment_only":true}),
    )
}
