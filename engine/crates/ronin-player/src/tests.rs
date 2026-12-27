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

#[test]
fn desktop_navigation_freezes_ticks_and_reuses_cached_hud() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let game = Game::open(&root, "courtyard", 48291)?;
    let options = Options {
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
    };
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
    Ok(())
}
