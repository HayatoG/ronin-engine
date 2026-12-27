use crate::desktop::binary;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn ronin(root: &Path, args: &[&str]) -> Result<Value> {
    let out = Command::new(binary("ronin").canonicalize()?)
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()?;
    let v: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("{args:?} {}", String::from_utf8_lossy(&out.stderr)))?;
    ensure!(
        out.status.success() && v["ok"] == true,
        "E_GUIDE: {args:?} {v}"
    );
    Ok(v)
}

pub fn guide() -> Result<Value> {
    crate::cargo::run(&[
        "build",
        "--locked",
        "--offline",
        "-p",
        "ronin-cli",
        "-p",
        "ronin-player",
    ])?;
    let dir = tempfile::tempdir()?;
    let work = dir.path();
    ronin(work, &["capabilities"])?;
    let first = ronin(work, &["new", "prototype", "--template", "third-person"])?;
    let root = work.join("prototype");
    let baseline = ronin(&root, &["test", "--scenario", "walk"])?;
    ensure!(
        root.join("AGENTS.md").is_file()
            && baseline["result"]["final"]["flags"]["victory"] == false,
        "E_TEMPLATE"
    );
    let mut snippets = include_str!("../../docs/making-games.md")
        .split("```json")
        .skip(1)
        .map(|x| x.split("```").next().unwrap());
    let edit = snippets
        .next()
        .context("E_GUIDE: missing batch")?
        .replace("REV", first["revision"].as_str().unwrap())
        .replace("\"ID\"", "\"prototype\"");
    fs::write(root.join("edit.json"), edit)?;
    let plan = ronin(&root, &["plan", "--batch", "edit.json"])?;
    let applied = ronin(&root, &["apply", "--batch", "edit.json"])?;
    ensure!(plan["changed"] == applied["changed"], "E_GUIDE: marker");
    fs::write(
        root.join("tests/walk_to_sign.json"),
        snippets.next().context("E_GUIDE: scenario")?,
    )?;
    let walk = ronin(&root, &["test", "--scenario", "walk_to_sign"])?;
    ensure!(
        walk["result"]["final"]["target"] == "south",
        "E_GUIDE: wrong target"
    );
    ronin(work, &["example", "copy", "shrine", "--out", "shrine"])?;
    let shrine = work.join("shrine");
    ronin(&shrine, &["check"])?;
    ronin(
        &shrine,
        &[
            "inspect",
            "--scene",
            "courtyard",
            "--entity",
            "reward_chest",
        ],
    )?;
    ronin(&shrine, &["test", "--scenario", "locked_gate"])?;
    let full = ronin(
        &shrine,
        &[
            "simulate",
            "--scenario",
            "complete_run",
            "--seed",
            "48291",
            "--headless",
        ],
    )?;
    let forge = ronin(&shrine, &["forge", "inspect", "--asset", "gate_frame"])?;
    Ok(
        json!({"ok":true,"shrine":full["result"]["final"]["digest"],"gate":forge["result"]["asset_revision"],
     "template":first["revision"],"edited":applied["revision"],"focused":walk["result"]["final"]["target"]}),
    )
}

pub fn verify() -> Result<Value> {
    let docs = guide()?;
    let root = Path::new("examples/lanterns");
    let info = ronin(root, &["check"])?;
    ensure!(
        root.join("game-spec.md").exists() && root.join("development.md").exists(),
        "E_CHALLENGE: missing log"
    );
    let map = ronin(root, &["inspect"])?;
    let mut counts = std::collections::BTreeMap::new();
    let mut new_asset = false;
    for v in map["result"]["entities"]
        .as_object()
        .context("E_CHALLENGE: empty")?
        .values()
    {
        if let Some(asset) = v["asset"].as_str() {
            *counts.entry(asset).or_insert(0) += 1;
            if !matches!(asset, "ronin" | "floor" | "garden")
                && root
                    .join(format!("assets/source/{asset}.forge.json"))
                    .is_file()
            {
                new_asset = true;
            }
        }
    }
    ensure!(
        new_asset
            && counts.values().any(|&n| n >= 3)
            && fs::read_dir(root.join("prefabs"))?.next().is_some(),
        "E_CHALLENGE: missing original asset or instances"
    );
    let source = fs::read_to_string(root.join("src/main.ts"))?;
    ensure!(
        source.contains("defineGame") && !source.contains("reward_chest"),
        "E_GAMEPLAY: missing game logic"
    );
    let miss = ronin(root, &["test", "--scenario", "negative", "--headless"])?;
    let pass = ronin(root, &["test", "--scenario", "complete_run", "--headless"])?;
    let final_state = &pass["result"]["final"];
    ensure!(
        miss["result"]["final"]["flags"]["victory"] == false
            && final_state["flags"]["victory"] == true
            && final_state["objective"].is_string(),
        "E_CHALLENGE: missing goal or negative test"
    );
    let frames = ronin_testkit::load(root, "complete_run")?.frames()?;
    let mut restart = ronin_game::Game::open(
        root,
        "main",
        pass["result"]["seed"].as_u64().context("E_SEED")?,
    )?;
    ensure!(
        !restart.state.flags.victory && restart.state.items.is_empty(),
        "E_CHALLENGE: initial state"
    );
    for input in &frames {
        restart.step(input)?;
    }
    ensure!(&restart.snapshot() == final_state, "E_REPEAT");
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("Prévia móvel");
    let preview = ronin(root, &["preview", "--out", out.to_str().context("E_PATH")?])?;
    let seed = preview["result"]["record"]["seed"].to_string();
    let replay = Command::new(out.join(format!("ronin-player{}", std::env::consts::EXE_SUFFIX)))
        .current_dir(tmp.path())
        .args([
            "--headless",
            "--expect-victory",
            "--json",
            "--seed",
            &seed,
            "--inputs",
        ])
        .arg(out.join("inputs.json"))
        .output()?;
    ensure!(
        replay.status.success(),
        "E_PLAYER: {}",
        String::from_utf8_lossy(&replay.stderr)
    );
    let independent: Value = serde_json::from_slice(&replay.stdout)?;
    ensure!(
        &independent["game"] == final_state
            && ronin_player::load_inputs(&out.join("inputs.json"))? == frames,
        "E_REPLAY: independent player"
    );
    Ok(
        json!({"ok":true,"docs":docs,"project":info["result"],"asset_instances":counts,
   "negative":miss["result"],"complete":pass["result"],"record":preview["result"]["record"],"independent":true}),
    )
}

pub fn desktop() -> Result<Value> {
    crate::cargo::run(&[
        "build",
        "--locked",
        "--offline",
        "-p",
        "ronin-cli",
        "-p",
        "ronin-player",
    ])?;
    let root = Path::new("examples/lanterns");
    let spec = ronin_testkit::load(root, "complete_run")?;
    let out = Path::new("dist/dev/Lanternas");
    if out.try_exists()? {
        let backup = tempfile::Builder::new()
            .prefix("preview-prev-")
            .tempdir_in("target")?
            .keep();
        fs::rename(out, backup.join("Lanternas"))?;
    }
    let preview = ronin_agent::preview::build(root, out, "complete_run")?;
    let out = out.canonicalize()?;
    let dir = Path::new("target/lanterns");
    fs::create_dir_all(dir)?;
    let work = tempfile::tempdir()?;
    let cmd = Command::new(out.join(format!("ronin-player{}", std::env::consts::EXE_SUFFIX)))
        .current_dir(work.path())
        .args([
            "--width",
            "960",
            "--height",
            "540",
            "--expect-victory",
            "--json",
            "--seed",
            &spec.seed.to_string(),
            "--inputs",
        ])
        .arg(out.join("inputs.json"))
        .arg("--save")
        .arg(work.path().join("slot.json"))
        .output()?;
    ensure!(
        cmd.status.success(),
        "E_WINDOW: {}",
        String::from_utf8_lossy(&cmd.stderr)
    );
    let played: Value = serde_json::from_slice(&cmd.stdout)?;
    ensure!(
        played["game"]["digest"] == preview["record"]["final"]
            && played["frames"].as_u64().unwrap_or_default() > 1
            && played["hud"]["actions"]
                .as_array()
                .is_some_and(|items| items.iter().any(|s| s == "restart")),
        "E_DESKTOP: {played}"
    );
    let mut game = ronin_game::Game::open(root, &spec.fixture, spec.seed)?;
    let mut gpu = ronin_render::Renderer::offscreen()?;
    let mut extract = ronin_render::Extractor::default();
    let mut ui = ronin_player::Interface::default();
    let mut captures = vec![];
    let frames = spec.frames()?;
    let mut previous = 0;
    use ronin_ui::{Model, Screen};
    for (tick, screen, file) in [
        (0, Screen::Start, "intro"),
        (6, Screen::Playing, "play"),
        (frames.len() / 2, Screen::Playing, "middle"),
        (frames.len(), Screen::Victory, "finish"),
    ] {
        for f in &frames[previous..tick] {
            game.step(f)?;
        }
        previous = tick;
        let (w, h) = (1280, 720);
        let model = Model::game(&game, screen);
        let tree = model.tree(w, h);
        let mut frame =
            extract.extract(&game, ronin_render::Camera::game(&game, "player", w, h)?)?;
        ui.paint(model, w, h, &mut frame)?;
        gpu.draw(&frame, w, h)?;
        let capture = gpu.capture(&frame)?.finish(&gpu.device)?;
        capture.color.save(dir.join(format!("{file}.png")))?;
        captures.push(json!({"file":format!("{file}.png"),"tick":tick,"tree":tree,"hash":capture.metadata["buffers_blake3"]["color"]}));
    }
    Ok(json!({"ok":true,"window":played,"captures":captures,"preview":preview}))
}
