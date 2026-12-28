//! Local development build. Release packaging adds an audited inventory and
//! an independent SDK later. This task intentionally exercises the desktop.
use anyhow::{Context, Result, ensure};
use ronin_game::Game;
use ronin_render::{Camera, Extractor, Renderer};
use ronin_ui::Screen;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

fn hud(game: &Game) -> Result<Value> {
    let mut gpu = Renderer::offscreen()?;
    let mut extract = Extractor::default();
    let mut ui = ronin_player::Interface::default();
    let mut checks = Vec::new();
    for (w, h) in [(1280, 720), (1920, 1080), (1024, 768)] {
        let mut frame = extract.extract(game, Camera::game(game, "player", w, h)?)?;
        gpu.draw(&frame, w, h)?;
        let base = gpu.capture(&frame)?.finish(&gpu.device)?;
        for screen in [
            Screen::Start,
            Screen::Playing,
            Screen::Paused,
            Screen::Victory,
        ] {
            let model = ronin_player::presentation(game, screen);
            let tree = model.tree(w, h);
            let controls = tree["children"].as_array().context("E_HUD: no tree")?;
            let mut buttons = 0;
            for node in controls {
                let [x, y, dx, dy]: [f32; 4] = serde_json::from_value(node["rect"].clone())?;
                ensure!(
                    x >= 0.
                        && y >= 0.
                        && dx > 0.
                        && dy > 0.
                        && x + dx <= w as f32 + 0.01
                        && y + dy <= h as f32 + 0.01,
                    "E_HUD: {screen:?} {w}x{h} {node}"
                );
                if let Some(index) = node["index"].as_u64() {
                    ensure!(
                        model.hit(w, h, x + dx / 2., y + dy / 2.) == Some(index as usize),
                        "E_HIT: {node}"
                    );
                    buttons += 1;
                }
            }
            ensure!(
                !controls.is_empty() && buttons == model.actions().len(),
                "E_FOCUS: {tree}"
            );
            ui.paint(model, w, h, &mut frame)?;
            gpu.draw(&frame, w, h)?;
            let composed = gpu.capture(&frame)?.finish(&gpu.device)?;
            ensure!(
                composed.ids == base.ids
                    && composed.depth == base.depth
                    && composed.color != base.color,
                "E_HUD: overlay changed a geometry pass or missing color"
            );
            let name = format!("{screen:?}-{w}");
            composed.color.save(format!("target/desktop/{name}.png"))?;
            checks
                .push(json!({"layout":tree,"color":composed.metadata["buffers_blake3"]["color"]}));
        }
    }
    Ok(json!({"backend":gpu.metrics()["backend"],"cases":checks}))
}

pub fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for item in fs::read_dir(from)? {
        let e = item?;
        let dst = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dst)?;
        } else {
            ensure!(e.file_type()?.is_file(), "E_PATH: unexpected entry");
            fs::copy(e.path(), dst)?;
        }
    }
    Ok(())
}

pub fn binary(name: &str) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "target".into());
    target
        .join("debug")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn prepare(root: &Path, folder: &Path) -> Result<PathBuf> {
    crate::cargo::run(&["build", "--locked", "--offline", "-p", "ronin-player"])?;
    let parent = folder.parent().context("E_PATH")?;
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let output = folder;
    let folder = staging.path();
    fs::copy("notices/Ubuntu-Font.txt", folder.join("Ubuntu-Font.txt"))?;
    fs::write(
        folder.join("LEIA-ME.txt"),
        include_str!("../../docs/desktop.md"),
    )?;
    let dest = folder.join("Content");
    for path in [
        "scenes",
        "prefabs",
        "scripts",
        "src",
        "input",
        "assets/runtime",
    ] {
        if matches!(path, "scripts" | "src") && !root.join(path).is_dir() {
            continue;
        }
        copy_dir(&root.join(path), &dest.join(path))?;
    }
    for path in ["ronin.toml", "assets/manifest.json"] {
        fs::copy(root.join(path), dest.join(path))?;
    }
    let bin = binary("ronin-player");
    let local = folder.join(bin.file_name().context("E_EXE")?);
    fs::copy(bin, &local)?;
    if output.try_exists()? {
        let backup = tempfile::Builder::new()
            .prefix("desktop-prev-")
            .tempdir_in("target")?
            .keep();
        fs::rename(output, backup.join("Santuario"))?;
    }
    fs::rename(folder, output)?;
    Ok(output.join(local.file_name().context("E_EXE")?))
}

fn window(bin: &Path, inputs: &Path, save: &Path, name: &str, args: &[&str]) -> Result<Value> {
    let path = Path::new("target/desktop").join(format!("{name}.json"));
    let mut child = Command::new(bin.canonicalize()?)
        .args([
            "--json",
            "--expect-victory",
            "--width",
            "960",
            "--height",
            "540",
            "--inputs",
        ])
        .arg(inputs.canonicalize()?)
        .arg("--save")
        .arg(save)
        .args(args)
        .current_dir(save.parent().context("E_TEMP")?)
        .stdout(fs::File::create(&path)?)
        .spawn()?;
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > Duration::from_secs(75) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("E_TIMEOUT: {name}");
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let bytes = fs::read(path)?;
    ensure!(
        status.success(),
        "E_PLAYER: {name} {status} {}",
        String::from_utf8_lossy(&bytes)
    );
    let v: Value = serde_json::from_slice(&bytes)?;
    ensure!(
        v["game"]["flags"]["victory"] == true
            && v["game"]["inventory"]["seal"] == 0
            && v["frames"].as_u64().is_some_and(|n| n > 1),
        "E_VICTORY: {name}"
    );
    Ok(v)
}

pub fn verify() -> Result<Value> {
    let root = Path::new("examples/courtyard");
    let output = Path::new("target/desktop");
    fs::create_dir_all(output)?;
    let tmp = tempfile::tempdir()?;
    let build = Path::new("dist/dev/Santuario");
    let bin = prepare(root, build)?;
    let run = ronin_testkit::load(root, "complete_run")?;
    let frames = run.frames()?;
    let inputs = tmp.path().join("demo.json");
    let save = tmp.path().join("slot.json");
    fs::write(&inputs, serde_json::to_vec(&frames)?)?;
    let mut game = Game::open(root, &run.fixture, run.seed)?;
    for input in &frames[..18] {
        game.step(input)?;
    }
    let rendering = hud(&game)?;
    let full = window(&bin, &inputs, &save, "full", &["--save-at", "130"])?;
    let saved = ronin_game::save::read(root, &save)?;
    ensure!(
        saved.tick() == 130 && saved.state.flags.gate_open && !saved.state.flags.chest_open,
        "E_SAVE: gate state"
    );
    let reload = window(&bin, &inputs, &save, "load", &["--load", "--silent"])?;
    ensure!(
        reload["audio"]["backend"] == "silent" && full["game"] == reload["game"],
        "E_RESUME: {} vs {}",
        full["game"],
        reload["game"]
    );
    Ok(
        json!({"ok":true,"version":env!("CARGO_PKG_VERSION"),"development":bin,"hud":rendering,"window":full,"resumed":reload}),
    )
}
