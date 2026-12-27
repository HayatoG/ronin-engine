//! Record normal input only. A cross-revision run is always an explicit choice.
use anyhow::{Context, Result, ensure};
use ronin_game::Game;
use ronin_replay::{Replay, diagnosis};
use serde_json::{Value, json};
use std::{path::Path, time::Instant};

pub fn record(root: &Path, scenario: &str, out: &Path, marks: &[u64]) -> Result<Value> {
    let spec = ronin_testkit::load(root, scenario)?;
    let mut game = Game::open(root, &spec.fixture, spec.seed)?;
    let mut tape = Replay::new(root, &game)?;
    ensure!(
        marks.iter().all(|tick| (1..=spec.max_ticks).contains(tick)),
        "E_INPUT: marker outside input sequence"
    );
    for frame in &spec.frames()? {
        game.step(frame)?;
        tape.push(frame, &game)?;
        if marks.contains(&game.tick()) {
            tape.mark("issue")?;
        }
    }
    ensure!(!out.try_exists()?, "E_CONFLICT: choose a fresh replay path");
    tape.write(out)?;
    Ok(
        json!({"revision":game.project.revision,"scenario":scenario,"artifacts":[out],"ticks":game.tick(),
  "markers":tape.markers,"state":game.snapshot(),"input_hash":spec.input_hash()?}),
    )
}

pub fn inspect(
    root: &Path,
    tape: &Replay,
    tick: Option<u64>,
    before: Option<u64>,
    cross: bool,
) -> Result<Value> {
    let start = Instant::now();
    let t = tick.unwrap_or(tape.inputs.len() as u64);
    let game = tape.seek(root, t, cross)?;
    let cost = start.elapsed().as_micros();
    let mut result = json!({"revision":game.project.revision,"header":tape.header,
    "ticks":tape.inputs.len(),"tick":t,"state":game.snapshot(),"markers":tape.markers.iter().take(32).collect::<Vec<_>>(),
    "marker_count":tape.markers.len(),"strict":!cross,
    "metrics":{"seek_origin":0,"stepped":t,"seek_us":cost,"checkpoint":"origin"}});
    if let Some(n) = before {
        ensure!(
            !cross,
            "E_CONTRACT: issue context needs its original revision"
        );
        result["context"] = diagnosis::context(root, tape, t, n)?;
    }
    Ok(result)
}

pub fn compare(
    root: &Path,
    left: &Replay,
    other: &Path,
    right: &Replay,
    cross: bool,
    reduced: Option<&Path>,
) -> Result<Value> {
    let mut diff = diagnosis::compare(root, left, other, right, cross)?;
    if let Some(out) = reduced {
        let tick = diff["first"]["tick"]
            .as_u64()
            .context("E_NO_DIFFERENCE: nothing to reduce")?;
        ensure!(
            tick > 0 && !out.try_exists()?,
            "E_CONFLICT: select a new directory and a nonempty prefix"
        );
        let dir = out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let stage = tempfile::tempdir_in(dir)?;
        let a = diagnosis::prefix(root, left, tick.min(left.inputs.len() as u64))?;
        let b = diagnosis::prefix(other, right, tick.min(right.inputs.len() as u64))?;
        let check = diagnosis::compare(root, &a, other, &b, cross)?;
        ensure!(
            check["first"]["tick"] == tick && check["first"]["field"] == diff["first"]["field"],
            "E_REDUCE: lost divergence"
        );
        a.write(&stage.path().join("left.json"))?;
        b.write(&stage.path().join("right.json"))?;
        std::fs::rename(stage.path(), out)?;
        diff["artifacts"] = json!([out.join("left.json"), out.join("right.json")]);
        diff["reduced_through"] = json!(tick);
    }
    Ok(diff)
}
