use super::*;

fn sample(button: &str) -> DesktopInput {
    let mut frame = InputFrame::default();
    if !button.is_empty() {
        frame.held.insert(button.into());
    }
    DesktopInput {
        frame,
        click: None,
        window: [1280, 720],
    }
}

fn silent() -> Options {
    Options {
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

    rt.session.game.project.scene = "islands".into();
    rt.session.game.project.title = Some("Ilhas de âmbar".into());
    rt.session.game.state.flags.victory = true;
    rt.step(sample(""))?;
    assert_eq!(rt.screen, Screen::Victory);
    assert_eq!(rt.model().title, "Ilhas de âmbar");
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
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lanterns");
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
