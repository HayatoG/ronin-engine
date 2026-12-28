use crate::desktop::binary;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

pub(crate) fn ronin(root: &Path, args: &[&str]) -> Result<Value> {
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
    let reconstructed = rebuild(root)?;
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
        final_state["digest"] == reconstructed["digest"],
        "E_REBUILD: gameplay differs"
    );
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
    let mut without = ronin_game::Game::open(root, &restart.scene, restart.seed)?;
    let mut stationary = ronin_game::Game::open(root, &restart.scene, restart.seed)?;
    for input in &frames {
        let mut walking = input.clone();
        walking.held.clear();
        without.step(&walking)?;
        let mut buttons = input.clone();
        buttons.movement = [0.; 2];
        stationary.step(&buttons)?;
        ensure!(
            !without.state.flags.victory && !stationary.state.flags.victory,
            "E_BYPASS: victory without collecting"
        );
    }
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
        json!({"ok":true,"docs":docs,"project":info["result"],"asset_instances":counts,"rebuild":reconstructed,
   "negative":miss["result"],"complete":pass["result"],"record":preview["result"]["record"],"independent":true,"walking_only_win":false,"stationary_win":false}),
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
    use ronin_ui::Screen;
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
        let model = ronin_player::presentation(&game, screen);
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

/// Rebuild the authored world in order. Only the project revision is
/// refreshed because script edits and generation counters are local.
fn rebuild(source: &Path) -> Result<Value> {
    let work = tempfile::tempdir()?;
    ronin(
        work.path(),
        &["new", "lanterns", "--template", "third-person"],
    )?;
    let target = work.path().join("lanterns");
    for key in [
        "ronin.toml",
        "src/main.ts",
        "tests/negative.json",
        "tests/complete_run.json",
    ] {
        fs::copy(source.join(key), target.join(key))?;
    }
    let mut rev = ronin(&target, &["check"])?["revision"].take();
    let mut batches = fs::read_dir(source.join("authoring"))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    batches.sort();
    let mut log = Vec::new();
    for path in batches {
        if path.extension().is_none_or(|s| s != "json") {
            continue;
        }
        let mut batch: Value = serde_json::from_slice(&fs::read(path)?)?;
        batch["expected_revision"] = rev;
        fs::write(target.join("edit.json"), serde_json::to_vec(&batch)?)?;
        let plan = ronin(&target, &["plan", "--batch", "edit.json"])?;
        let result = ronin(&target, &["apply", "--batch", "edit.json"])?;
        ensure!(plan["changed"] == result["changed"], "E_DIFF: edit plan");
        rev = result["revision"].clone();
        log.push(json!({"id":batch["request_id"],"revision":rev,"operations":batch["operations"].as_array().unwrap().len()}));
    }
    let original = ronin_project::load(source)?;
    let rebuilt = ronin_project::load(&target)?;
    ensure!(
        original.revision == rebuilt.revision,
        "E_REBUILD: project content differs {} != {}",
        original.revision,
        rebuilt.revision
    );
    let replay = ronin(&target, &["test", "--scenario", "complete_run"])?;
    Ok(
        json!({"content":rebuilt.revision,"batches":log,"digest":replay["result"]["final"]["digest"]}),
    )
}
