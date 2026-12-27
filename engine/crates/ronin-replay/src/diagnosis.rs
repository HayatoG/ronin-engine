//! Replay analysis uses the same stepping code as playback, with global,
//! one-based frame numbers even when a new scene resets the local clock.
use crate::Replay;
use anyhow::{Result, ensure};
use ronin_core::InputFrame;
use ronin_game::Game;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
    path::Path,
};

#[cfg(test)]
mod tests;

const MAX_BEFORE: u64 = 120;
const MAX_MARKERS: usize = 8;
const FRAME_BYTES: usize = 52 * 1024;

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// First unequal leaf, with JSON Pointer escaping. A missing key and an
/// explicitly present null are distinct, even when both values print as null.
fn difference(path: &str, a: Option<&Value>, b: Option<&Value>) -> Option<Value> {
    if a == b {
        return None;
    }
    match (a, b) {
        (Some(Value::Object(l)), Some(Value::Object(r))) => {
            let keys: BTreeSet<_> = l.keys().chain(r.keys()).collect();
            keys.into_iter().find_map(|key| {
                difference(&format!("{path}/{}", escape(key)), l.get(key), r.get(key))
            })
        }
        (Some(Value::Array(l)), Some(Value::Array(r))) => (0..l.len().max(r.len()))
            .find_map(|i| difference(&format!("{path}/{i}"), l.get(i), r.get(i))),
        _ => Some(json!({"field":path, "left":a, "right":b,
                          "left_present":a.is_some(), "right_present":b.is_some()})),
    }
}

fn gameplay(a: &Game, b: &Game) -> Result<Option<Value>> {
    if a.state != b.state {
        let l = serde_json::to_value(&a.state)?;
        let r = serde_json::to_value(&b.state)?;
        // Show displacement before consequences such as a new walk cycle.
        for name in [
            "position",
            "contacts",
            "yaw",
            "pitch",
            "flags",
            "inventory",
            "items",
            "custom_flags",
            "script_state",
        ] {
            if let Some(diff) = difference(&format!("/{name}"), l.get(name), r.get(name)) {
                return Ok(Some(diff));
            }
        }
        return Ok(difference("", Some(&l), Some(&r)));
    }
    if a.sim.digest() != b.sim.digest() {
        // Do not mistake provenance, an inert button or the baked geometry of a
        // different revision for an observed gameplay divergence.
        let l = serde_json::to_value(a.sim.logical_state())?;
        let r = serde_json::to_value(b.sim.logical_state())?;
        for name in ["physics", "rng", "future"] {
            if let Some(diff) = difference(
                &format!("/{name}"),
                l["state"].get(name),
                r["state"].get(name),
            ) {
                return Ok(Some(diff));
            }
        }
        // A script can consume an interaction without changing its own state.
        let l: BTreeSet<_> = a.world().query("Interaction")?.into_iter().collect();
        let r: BTreeSet<_> = b.world().query("Interaction")?.into_iter().collect();
        for id in l.symmetric_difference(&r) {
            if a.world().contains(id) && b.world().contains(id) {
                return Ok(Some(
                    json!({"field":format!("/entities/{}/Interaction",escape(&id.0)),
                    "entity":id.0,"left":l.contains(id),"right":r.contains(id)}),
                ));
            }
        }
    }
    Ok(None)
}

/// Strict playback validates both recordings. Cross mode compares independently
/// simulated outcomes against their respective roots, not recorded hashes.
pub fn compare(
    left_root: &Path,
    left: &Replay,
    right_root: &Path,
    right: &Replay,
    cross: bool,
) -> Result<Value> {
    ensure!(
        cross || left.header == right.header,
        "E_REPLAY_INCOMPATIBLE: comparison requires matching headers or explicit cross mode"
    );
    let mut a = left.start(left_root, cross)?;
    let mut b = right.start(right_root, cross)?;
    let common = left.inputs.len().min(right.inputs.len()) as u64;
    let mut first = None;
    let mut input_diff = None;
    let mut replayed = 0;
    for tick in 1..=common {
        left.advance(left_root, &mut a, tick, cross)?;
        right.advance(right_root, &mut b, tick, cross)?;
        replayed = tick;
        let i = tick as usize - 1;
        let (x, y) = (&left.inputs[i], &right.inputs[i]);
        if input_diff.is_none() && x != y {
            input_diff = difference(
                "/input",
                Some(&serde_json::to_value(x)?),
                Some(&serde_json::to_value(y)?),
            );
            if let Some(d) = &mut input_diff {
                d["tick"] = json!(tick);
                d["kind"] = json!("input");
                d["entity"] = json!("player");
            }
        }
        let diff = if !cross && a.scene != b.scene {
            Some(json!({"field":"/scene","left":a.scene,"right":b.scene}))
        } else if a.tick() != b.tick() {
            Some(json!({"field":"/local_tick","left":a.tick(),"right":b.tick()}))
        } else {
            gameplay(&a, &b)?
        };
        if let Some(mut d) = diff {
            d["tick"] = json!(tick);
            d["kind"] = json!("gameplay");
            if d.get("entity").is_none() {
                d["entity"] = if let Some(clip) =
                    d["field"].as_str().and_then(|p| p.strip_prefix("/clips/"))
                {
                    json!(clip.split('/').next())
                } else if a.world().contains(&"player".into())
                    || b.world().contains(&"player".into())
                {
                    json!("player")
                } else {
                    Value::Null
                };
            }
            d["left_scene"] = json!(a.scene);
            d["right_scene"] = json!(b.scene);
            first = Some(d);
            break;
        }
    }
    if first.is_none() && left.inputs.len() != right.inputs.len() {
        first = Some(
            json!({"tick":common+1,"kind":"length","field":"/ticks","entity":null,
            "left":left.inputs.len(),"right":right.inputs.len()}),
        );
    }
    let first = first.or(input_diff);
    Ok(
        json!({"equal":first.is_none(),"first":first,"cross":cross,"replayed_ticks":replayed,
        "left_ticks":left.inputs.len(),"right_ticks":right.inputs.len()}),
    )
}

/// Keep the most recent frames, including the selected one. Reserve room for
/// marker labels and the transport envelope separately from the frame budget.
pub fn context(root: &Path, replay: &Replay, tick: u64, before: u64) -> Result<Value> {
    ensure!(
        (1..=replay.inputs.len() as u64).contains(&tick),
        "E_REPLAY_SEQUENCE: tick {tick}"
    );
    let start = tick.saturating_sub(before.min(MAX_BEFORE)).max(1);
    let mut game = replay.seek(root, start - 1, false)?;
    let mut frames = VecDeque::new();
    let mut bytes = 0;
    for n in start..=tick {
        replay.advance(root, &mut game, n, false)?;
        let mut row = serde_json::to_value(&game.state)?;
        row["tick"] = json!(n);
        row["local_tick"] = json!(game.tick());
        row["scene"] = json!(game.scene);
        row["input"] = serde_json::to_value(&replay.inputs[n as usize - 1])?;
        let size = serde_json::to_vec(&row)?.len() + 1;
        ensure!(
            n < tick || size <= FRAME_BYTES,
            "E_LIMIT: replay context frame at tick {n}"
        );
        bytes += size;
        frames.push_back((size, row));
        while bytes > FRAME_BYTES
            && let Some((old, _)) = frames.pop_front()
        {
            bytes -= old;
        }
    }
    let frames: Vec<_> = frames.into_iter().map(|(_, row)| row).collect();
    let from = tick + 1 - frames.len() as u64;
    // Accept imported logs with several labels at a tick or unordered markers.
    let mut markers = Vec::new();
    for marker in &replay.markers {
        if let Some(at) = marker["tick"].as_u64().filter(|&at| at <= tick) {
            let i = markers.partition_point(|&(t, _)| t <= at);
            markers.insert(i, (at, marker));
            if markers.len() > MAX_MARKERS {
                markers.remove(0);
            }
        }
    }
    let markers: Vec<_> = markers.into_iter().map(|(_, m)| m).collect();
    Ok(
        json!({"tick":tick,"from":from,"through":tick,"frames":frames,"markers":markers,
        "truncated":from>tick.saturating_sub(before).max(1),"replayed_ticks":tick,"from_origin":true}),
    )
}

/// Verify the retained prefix before handing out a shortened reproducer.
pub fn prefix(root: &Path, replay: &Replay, through: u64) -> Result<Replay> {
    replay.seek(root, through, false)?;
    replay.branch(through)
}

/// Replace exactly one input and record fresh digests for the entire suffix.
/// Subsequent scene changes and annotations remain at their global ticks.
pub fn branch(root: &Path, replay: &Replay, tick: u64, input: &InputFrame) -> Result<Replay> {
    ensure!(
        (1..=replay.inputs.len() as u64).contains(&tick),
        "E_REPLAY_SEQUENCE: tick {tick}"
    );
    input.validate()?;
    let mut game = replay.seek(root, tick - 1, false)?;
    let mut result = replay.branch(tick - 1)?;
    for n in tick..=replay.inputs.len() as u64 {
        if let Some(scene) = replay.scenes.get(&n) {
            result.change(scene)?;
            game = Game::open(root, scene, game.seed)?;
        }
        let frame = if n == tick {
            input
        } else {
            &replay.inputs[n as usize - 1]
        };
        game.step(frame)?;
        result.push(frame, &game)?;
    }
    result.markers.clone_from(&replay.markers);
    result.validate()?;
    Ok(result)
}
