use super::*;
mod hud;

fn sample(button: &str) -> DesktopInput {
    let mut frame = InputFrame::default();
    if !button.is_empty() {
        frame.held.insert(button.into());
    }
    DesktopInput {
        frame,
        window: [1280, 720],
        ..Default::default()
    }
}

fn silent() -> Options {
    Options {
        inputs: None,
        headless: false,
        record: None,
        mark_at: None,
        frames: None,
        auto_start: false,
        silent: true,
        ui_scale: 1.,
        effects_volume: 1.,
        ui_volume: 1.,
        save: None,
        load: false,
        save_at: None,
        expect_victory: false,
    }
}
#[test]
fn desktop_navigation_freezes_ticks_and_reuses_cached_hud() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let game = Game::open(&root, "courtyard", 48291)?;
    let options = silent();
    let mut rt = Runtime::new(Session {
        root,
        game,
        inputs: vec![],
        width: 1280,
        height: 720,
        camera: "player".into(),
        shadows: true,
        options,
    })?;
    assert_eq!(rt.screen, Screen::Start);
    rt.step(sample("next"))?;
    assert_eq!(rt.focus, 1);
    rt.step(sample("previous"))?;
    assert_eq!(rt.focus, 0);
    rt.step(sample("confirm"))?;
    assert_eq!(rt.screen, Screen::Playing);
    rt.step(sample(""))?;
    rt.step(sample("pause"))?;
    let paused = rt.session.game.snapshot();
    for _ in 0..60 {
        rt.step(sample("pause"))?;
    }
    assert_eq!(rt.screen, Screen::Paused);
    let a = rt.frame(640, 480, 0.)?.overlay.unwrap();
    let b = rt.frame(640, 480, 0.5)?.overlay.unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(rt.session.game.snapshot(), paused);
    assert_eq!(rt.audio.metrics()["duplicates"], 0);
    rt.step(sample(""))?;
    rt.step(sample("confirm"))?;
    rt.step(sample(""))?;
    assert_eq!(rt.session.game.tick(), 2);
    rt.step(sample("restart"))?;
    assert_eq!(rt.session.game.tick(), 0);
    assert_eq!(rt.audio.metrics()["backend"], "silent");

    rt.step(sample(""))?; // The game initializes its own flags on tick one.
    rt.session.game.project.scene = "islands".into();
    rt.session.game.project.title = Some("Ilhas de âmbar".into());
    rt.session
        .game
        .state
        .custom_flags
        .insert("victory".into(), true);
    rt.step(sample(""))?;
    assert_eq!(rt.screen, Screen::Victory);
    assert_eq!(rt.model().title.as_deref(), Some("Ilhas de âmbar"));
    assert_eq!(rt.model().theme, ronin_ui::Theme::Illustrated);
    let menu = rt.model().tree(1280, 720);
    let restart = menu["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["action"] == "restart")
        .unwrap();
    let [x, y, w, h]: [f32; 4] = serde_json::from_value(restart["rect"].clone())?;
    let mut click = sample("");
    click.click = Some([x + w / 2., y + h / 2.]);
    rt.step(click)?;
    assert_eq!(rt.session.game.tick(), 0);
    assert_eq!(rt.screen, Screen::Playing);
    assert!(!rt.session.game.state.flags.victory);
    Ok(())
}

#[test]
fn complete_a_public_scenario_click_restart_and_win_again() -> Result<()> {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for project in ["lanterns", "courtyard"] {
        verify_restart(examples.join(project))?;
    }
    // A kit-created game can exercise the actual menu path as well. Input
    // replays intentionally bypass player controls such as pause and restart.
    if let Some(path) = std::env::var_os("RONIN_TEST_RESTART_PROJECT") {
        verify_restart(PathBuf::from(path))?;
    }
    Ok(())
}

fn verify_restart(root: PathBuf) -> Result<()> {
    let spec = ronin_testkit::load(&root, "complete_run")?;
    let game = Game::open(&root, &spec.fixture, spec.seed)?;
    let frames = spec.frames()?;
    let mut rt = Runtime::new(Session {
        root,
        game,
        inputs: vec![],
        width: 1280,
        height: 720,
        camera: "player".into(),
        shadows: true,
        options: silent(),
    })?;
    rt.step(sample("confirm"))?;
    let initial = rt.session.game.snapshot();
    let mut first = None;
    for _ in 0..2 {
        assert_eq!(rt.screen, Screen::Playing);
        assert_eq!(rt.session.game.snapshot(), initial);
        for input in &frames {
            let mut sample = sample("");
            sample.frame = input.clone();
            rt.step(sample)?;
            if rt.screen == Screen::Victory {
                break;
            }
        }
        assert_eq!(rt.screen, Screen::Victory);
        let last = rt.session.game.snapshot();
        assert_eq!(first.get_or_insert_with(|| last.clone()), &last);
        let menu = rt.model().tree(1280, 720);
        let rect = menu["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["action"] == "restart")
            .context("restart")?;
        let [x, y, w, h]: [f32; 4] = serde_json::from_value(rect["rect"].clone())?;
        let mut click = sample("");
        click.click = Some([x + w / 2., y + h / 2.]);
        rt.step(click)?;
    }
    assert_eq!(rt.session.game.snapshot(), initial);
    Ok(())
}

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Result<Self> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        // Parallel tests can observe the same wall-clock tick and process ID.
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("ronin record {}-{now}-{id}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn session(&self) -> Result<Session> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
        Ok(Session {
            game: Game::open(&root, "courtyard", 48291)?,
            root,
            inputs: Vec::new(),
            width: 640,
            height: 480,
            camera: "player".into(),
            shadows: true,
            options: Options {
                auto_start: true,
                save: Some(self.0.join("save.json")),
                record: Some(self.0.join("runs/play.replay.json")),
                ..silent()
            },
        })
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn mark_and_single_step_never_change_logical_input_or_digest() -> Result<()> {
    let tmp = Sandbox::new()?;
    let mut s = tmp.session()?;
    s.options.mark_at = Some(2);
    let mut rt = Runtime::new(s)?;
    let mut baseline = Game::open(&rt.session.root, "courtyard", 48291)?;
    rt.step(sample(""))?;
    baseline.step(&InputFrame::default())?;
    rt.step(sample("pause"))?;
    assert_eq!(rt.screen, Screen::Paused);
    let mut marker = sample("pause");
    marker.mark = true;
    rt.step(marker)?;
    assert_eq!(rt.session.game.snapshot(), baseline.snapshot());
    let mut step = sample("pause");
    step.step_once = true;
    step.frame.movement = [0., 1.];
    rt.step(step)?;
    let forward = InputFrame {
        movement: [0., 1.],
        ..Default::default()
    };
    baseline.step(&forward)?;
    for _ in 0..10 {
        rt.step(sample(""))?;
    }
    assert_eq!(rt.screen, Screen::Paused);
    assert_eq!(rt.session.game.snapshot(), baseline.snapshot());
    rt.command("save")?;
    assert_eq!(rt.saved["tick"], 2);
    rt.command("resume")?;
    rt.step(sample(""))?;
    baseline.step(&InputFrame::default())?;
    for key in ["load", "restart"] {
        rt.step(sample(key))?;
        assert_eq!(rt.session.game.snapshot(), baseline.snapshot());
        assert_eq!(rt.screen, Screen::Playing);
    }
    assert!(!tmp.0.join("runs").exists());
    let report = rt.recording.finish()?.unwrap();
    assert_eq!(report["ticks"], 3);
    assert_eq!(report["mark_reached"], true);
    let replay = ronin_replay::Replay::read(&tmp.0.join("runs/play.replay.json"))?;
    assert_eq!(
        replay.markers,
        [
            serde_json::json!({"tick":1,"label":"F8"}),
            serde_json::json!({"tick":2,"label":"mark_at"}),
        ]
    );
    assert_eq!(
        replay.inputs,
        [InputFrame::default(), forward, InputFrame::default()]
    );
    assert_eq!(
        replay.seek(&rt.session.root, 3, false)?.snapshot(),
        baseline.snapshot()
    );
    Ok(())
}

#[test]
fn headless_and_desktop_replay_the_same_recorded_ticks() -> Result<()> {
    let tmp = Sandbox::new()?;
    let mut s = tmp.session()?;
    let frames = ronin_testkit::load(&s.root, "complete_run")?.frames()?;
    let path = tmp.0.join("frames.json");
    std::fs::write(&path, serde_json::to_vec(&frames)?)?;
    s.options.inputs = Some(path);
    s.options.headless = true;
    s.options.frames = Some(185);
    s.options.mark_at = Some(184);
    let report = play(s)?;
    assert_eq!(report["record"]["ticks"], 185);
    assert_eq!(report["record"]["markers"][0]["tick"], 184);
    let replay = ronin_replay::Replay::read(&tmp.0.join("runs/play.replay.json"))?;
    assert_eq!(replay.inputs, frames[..185]);
    let mut second = tmp.session()?;
    second.options.record = Some(tmp.0.join("desktop.json"));
    second.inputs = replay.inputs.clone();
    let mut rt = Runtime::new(second)?;
    for i in 0..185 {
        // Live debugger and menu keys cannot interrupt scripted playback.
        let mut debug = sample("pause");
        debug.mark = true;
        debug.step_once = true;
        assert_eq!(rt.step(debug)?, i != 184);
    }
    let desktop = rt.recording.finish()?.unwrap();
    assert_eq!(desktop["markers"], serde_json::json!([]));
    let played = ronin_replay::Replay::read(&tmp.0.join("desktop.json"))?;
    assert_eq!(replay.digests, played.digests);
    assert_eq!(report["game"], rt.session.game.snapshot());
    assert_eq!(
        report["game"],
        replay.seek(&rt.session.root, 185, false)?.snapshot()
    );
    Ok(())
}

#[test]
fn incompatible_recording_options_preserve_existing_files() -> Result<()> {
    let tmp = Sandbox::new()?;
    let mut s = tmp.session()?;
    let out = tmp.0.join("protected.json");
    std::fs::write(&out, b"original")?;
    s.options.record = Some(out.clone());
    s.options.headless = true;
    s.options.load = true;
    assert!(play(s).unwrap_err().to_string().contains("E_REPLAY_ORIGIN"));
    let mut s = tmp.session()?;
    s.options.save = Some(out.clone());
    s.options.record = Some(out.clone());
    assert!(Runtime::new(s).is_err());
    let mut s = tmp.session()?;
    s.options.headless = true;
    s.options.mark_at = Some(11);
    s.options.frames = Some(10);
    s.options.record = Some(out.clone());
    assert!(play(s).is_err());
    assert_eq!(std::fs::read(out)?, b"original");
    Ok(())
}
