//! Keep all inputs, recordings and reductions local to the test project.
use anyhow::{Context, Result, ensure};
use ronin_game::Game;
use ronin_replay::Replay;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn invoke(root: &Path, args: &[&str], ok: bool) -> Result<Value> {
    let out = Command::new(crate::desktop::binary("ronin").canonicalize()?)
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()?;
    let result: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("E_CLI: {args:?} {}", String::from_utf8_lossy(&out.stderr)))?;
    ensure!(
        out.status.success() == ok && result["ok"] == ok,
        "E_CLI: {args:?} {result}"
    );
    Ok(result)
}

fn resume(root: &Path, out: &Path, transition: bool) -> Result<Value> {
    let spec = ronin_testkit::load(root, "complete_run")?;
    let start = if transition { "narrow_gate" } else { "main" };
    let inputs = spec.frames()?;
    let mut game = Game::open(root, start, spec.seed)?;
    let mut tape = Replay::new(root, &game)?;
    let point = if transition { 175 } else { 83 };
    let mut expected = vec![];
    let save = out.join("save.json");
    let mut saw_contact = false;
    let mut saw_timer = false;
    let mut saw_walk = false;
    for tick in 1..=930 {
        if transition && tick == 261 {
            tape.change(&spec.fixture)?;
            game = Game::open(root, &spec.fixture, spec.seed)?;
        }
        let f = inputs
            .get(game.tick() as usize)
            .cloned()
            .unwrap_or_default();
        game.step(&f)?;
        tape.push(&f, &game)?;
        saw_contact |= game
            .state
            .contacts
            .iter()
            .any(|c| c.starts_with("gate_frame/"));
        saw_timer |= game.state.script_state.contains_key("mensagem_ate");
        saw_walk |= game.state.walking;
        if tick == point {
            tape.mark("review")?;
            ronin_game::save::write(&game, &save)?;
        }
        if tick >= point {
            expected.push(game.snapshot());
        }
    }
    ensure!(
        saw_walk && if transition { saw_contact } else { saw_timer },
        "E_COVERAGE: contacts or timers"
    );
    let path = out.join(if transition {
        "transfer.json"
    } else {
        "timer.json"
    });
    tape.write(&path)?;
    let recorded = Replay::read(&path)?;
    let mut from_origin = recorded.seek(root, point, false)?;
    let mut from_save = ronin_game::save::read(root, &save)?;
    for (index, state) in expected.iter().enumerate() {
        let tick = point + index as u64;
        if index > 0 {
            recorded
                .advance(root, &mut from_origin, tick, false)
                .context("E_SEEK: origin")?;
            if let Err(e) = recorded.advance(root, &mut from_save, tick, false) {
                let restored = from_save.snapshot();
                let fields = state
                    .as_object()
                    .unwrap()
                    .keys()
                    .filter(|k| state[*k] != restored[*k])
                    .map(|k| json!({"field":k,"expected":state[k],"actual":restored[k]}))
                    .collect::<Vec<_>>();
                fs::write(
                    "target/resume-failure.json",
                    serde_json::to_vec_pretty(
                        &json!({"saved_tick":point,"first":tick,"fields":fields,"input":recorded.inputs[tick as usize-1],"previous":expected[index-1]}),
                    )?,
                )?;
                return Err(e.context(format!("E_SAVE_RESUME: {fields:?}")));
            }
        }
        ensure!(
            &from_origin.snapshot() == state && &from_save.snapshot() == state,
            "E_RESUME: tick {tick}"
        );
    }
    ensure!(
        expected.len() > 600 && from_origin.state.flags.victory,
        "E_SUFFIX: too short or no victory"
    );
    Ok(
        json!({"restored":point,"verified_suffix":expected.len()-1,"transition":recorded.scenes,"contacts":saw_contact,
 "timer":saw_timer,"walk":saw_walk,"digest":from_origin.sim.digest(),"fast_seek":false}),
    )
}

fn sessions(root: &Path) -> Result<Value> {
    let hub = ronin_agent::hub::Hub::new(root, false, |_, _, _| anyhow::bail!("headless"))?;
    let rev = ronin_authoring::revision(root)?;
    let call = |name: &str, id: &str, mut a: Value| -> Result<Value> {
        a["project_id"] = json!("courtyard");
        a["request_id"] = json!(id);
        a["session_id"] = json!("view");
        a["expected_revision"] = json!(rev);
        let (code, v) = hub.call(name, a, Default::default());
        ensure!(code == 0, "E_SESSION: {v}");
        Ok(v["result"].clone())
    };
    call("ronin_session", "start", json!({"action":"open"}))?;
    call("ronin_input", "actions", json!({"scenario":"complete_run"}))?;
    call("ronin_step", "travel", json!({"ticks":183}))?;
    call("ronin_session", "pause", json!({"action":"pause"}))?;
    let one = call("ronin_step", "single", json!({}))?;
    ensure!(
        one["state"]["tick"] == 184 && one["paused"] == true,
        "E_PAUSE"
    );
    call(
        "ronin_replay",
        "label",
        json!({"action":"mark","label":"check"}),
    )?;
    call(
        "ronin_replay",
        "export",
        json!({"action":"export","recording":"sample"}),
    )?;
    let sought = call(
        "ronin_replay",
        "seek",
        json!({"action":"seek","recording":"sample","tick":184}),
    )?;
    ensure!(sought["state"] == one["state"], "E_SEEK: paused world");
    call("ronin_session", "close", json!({"action":"close"}))?;
    Ok(json!({"ok":true,"tick":184,"markers":sought["markers"]}))
}

pub fn check_saves() -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let collision = resume(Path::new("examples/courtyard"), tmp.path(), true)?;
    let timer = resume(Path::new("examples/lanterns"), tmp.path(), false)?;
    Ok(json!({"ok":true,"collision":collision,"timer":timer}))
}
pub fn verify() -> Result<Value> {
    crate::cargo::run(&["build", "--offline", "--locked", "-p", "ronin-cli"])?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("Pátio");
    crate::desktop::copy_dir(Path::new("examples/courtyard"), &root)?;
    let name = ".ronin/runs/play.replay.json";
    let window = std::env::var("RONIN_REPLAY_GPU").as_deref() == Ok("1");
    let mut args = vec![
        "play",
        "--record",
        name,
        "--scenario",
        "complete_run",
        "--mark-at",
        "184",
        "--silent",
        "--expect-victory",
    ];
    if window {
        args.extend(["--width", "960", "--height", "540"]);
    } else {
        args.push("--headless");
    }
    invoke(&root, &args, true)?;
    let original = fs::read(root.join(name))?;
    let tape = Replay::read(&root.join(name))?;
    ensure!(
        tape.inputs.len() == 360 && tape.markers[0]["tick"] == 184,
        "E_RECORD"
    );
    let seek = invoke(&root, &["replay", name, "--seek", "184"], true)?;
    let ctx = invoke(
        &root,
        &["replay", name, "--marker", "0", "--context", "8"],
        true,
    )?;
    ensure!(
        ctx["result"]["state"] == seek["result"]["state"]
            && ctx["result"]["context"]["frames"]
                .as_array()
                .is_some_and(|v| v.len() >= 8),
        "E_CONTEXT"
    );
    fs::write(root.join("stop.json"), b"{}")?;
    invoke(
        &root,
        &[
            "replay",
            name,
            "--seek",
            "184",
            "--branch",
            "stop.json",
            "--out",
            "alt.json",
        ],
        true,
    )?;
    let diff = invoke(
        &root,
        &[
            "replay",
            name,
            "--compare",
            "alt.json",
            "--reduced",
            "minimal",
        ],
        true,
    )?;
    ensure!(
        diff["result"]["first"]["tick"] == 184
            && diff["result"]["first"]["field"].is_string()
            && fs::read(root.join(name))? == original,
        "E_REDUCE: {diff}"
    );
    let again = invoke(
        &root,
        &[
            "replay",
            "minimal/left.json",
            "--compare",
            "minimal/right.json",
        ],
        true,
    )?;
    ensure!(again["result"]["first"]["tick"] == 184, "E_REPRODUCE");
    let live = sessions(&root)?;
    let collision = resume(&root, tmp.path(), true)?;
    let timer = resume(Path::new("examples/lanterns"), tmp.path(), false)?;
    let folder = Path::new("target/replay");
    fs::create_dir_all(folder)?;
    fs::copy(root.join(name), folder.join("play.replay.json"))?;
    for file in ["left.json", "right.json"] {
        fs::copy(root.join("minimal").join(file), folder.join(file))?;
    }
    if window {
        for (source, path) in [("--replay", name), ("--scenario", "complete_run")] {
            let out = format!(".ronin/runs/{}.png", &source[2..]);
            invoke(
                &root,
                &[
                    "capture", source, path, "--camera", "player", "--tick", "184", "--out", &out,
                ],
                true,
            )?;
        }
        let capture = root.join(".ronin/runs/replay.png");
        ensure!(
            fs::read(&capture)? == fs::read(root.join(".ronin/runs/scenario.png"))?,
            "E_RENDER: replay mismatch"
        );
        fs::copy(capture, folder.join("frame.png"))?;
    }
    let config = root.join("ronin.toml");
    // Change exactly one existing project field. A duplicate TOML key would
    // abort parsing before replay compatibility can be tested.
    let original = fs::read_to_string(&config)?;
    let title = original
        .lines()
        .find(|line| line.starts_with("title = "))
        .context("E_FIXTURE: missing title")?;
    fs::write(
        &config,
        original.replacen(title, r#"title = "Alternate""#, 1),
    )?;
    let mismatch = invoke(&root, &["replay", name, "--seek", "1"], false)?;
    ensure!(
        mismatch["code"] == "E_REPLAY_INCOMPATIBLE",
        "E_STRICT: {mismatch}"
    );
    let explicit = invoke(
        &root,
        &["replay", name, "--cross-revision", "--seek", "184"],
        true,
    )?;
    ensure!(explicit["result"]["strict"] == false, "E_CROSS");
    Ok(
        json!({"ok":true,"window":window,"ticks":tape.inputs.len(),"session":live,"scene_change":collision,"script":timer,
 "seek":seek["result"]["metrics"],"marked":ctx["result"]["context"],"difference":diff["result"],"strict":mismatch["code"]}),
    )
}
