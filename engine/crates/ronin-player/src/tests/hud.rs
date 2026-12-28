use super::*;
use ronin_ui::{Label, Theme};
use std::fs;

// Reuse the very same entry scene name with completely different content.
fn scoreboard(root: &Path) -> Result<Game> {
    for dir in ["scripts", "scenes", "assets"] {
        fs::create_dir_all(root.join(dir))?;
    }
    fs::write(
        root.join("ronin.toml"),
        r#"
[project]
schema_version = 1
id = "points"
title = "Placar"
entry_scene = "scenes/courtyard.scene.json"
[simulation]
tick_hz = 60
seed = 48291
[gameplay]
language = "javascript"
entry = "scripts/game.js"
sdk_major = 1
[assets]
manifest = "assets/manifest.json"
[presentation]
objectives = [{ text = "Pontos {count}", count = "points" }]
[presentation.menu]
start = "Rodada"
"#,
    )?;
    fs::write(
        root.join("assets/manifest.json"),
        r#"{"schema_version":1,"assets":[]}"#,
    )?;
    fs::write(
        root.join("scenes/courtyard.scene.json"),
        r#"{"schema_version":1,"scene_id":"courtyard","entities":[]}"#,
    )?;
    fs::write(
        root.join("scripts/game.js"),
        r#"
var Ronin = { default: req => ({ commands: [
    { op: "item", entity: req.actor, item: "points", delta: 7 }
] }) };
"#,
    )?;
    Game::open(root, "courtyard", 48291)
}

#[test]
fn switch_to_scoreboard_replaces_labels_icons_and_cached_pixels() -> Result<()> {
    for (w, h) in [(1280, 720), (1024, 768)] {
        let tmp = Sandbox::new()?;
        let mut session = tmp.session()?;
        session.options.record = None;
        let mut rt = Runtime::new(session)?;
        rt.session.game.state.target = Some("key".into());
        rt.notify(Message::Saved, 140);
        let original = rt.model();
        assert_eq!(original.theme, Theme::Illustrated);
        assert_eq!(original.prompt, Some(Label::plain("Pegar a chave")));
        assert_eq!(original.status, Some(Label::plain("Partida salva")));
        assert_eq!(
            original
                .inventory
                .as_ref()
                .unwrap()
                .icon
                .as_ref()
                .unwrap()
                .id,
            "pouch"
        );
        let mut frame = rt.frame(w, h, 0.)?;
        let previous = frame.overlay.clone().unwrap();
        assert!(Arc::ptr_eq(
            &previous,
            &rt.frame(w, h, 0.)?.overlay.unwrap()
        ));

        let root = tmp.0.join("Content");
        let game = scoreboard(&root)?;
        assert_eq!(game.project.scene, rt.session.game.project.scene);
        rt.session.root = root;
        rt.replace(game);
        assert!(rt.status.is_none());
        let mut expected = Model::new(Screen::Playing);
        expected.title = Some("Placar".into());
        expected.menu.start = "Rodada".into();
        expected.objective = Some(Label::plain("Pontos 0"));
        assert_eq!(rt.model(), expected);
        rt.step(sample(""))?;
        expected.objective = Some(Label::plain("Pontos 7"));
        assert_eq!(rt.model(), expected);
        // Exercise the same cache and output slot, including all optional artwork.
        rt.ui.paint(rt.model(), w, h, &mut frame)?;
        let score = frame.overlay.take().unwrap();
        assert!(!Arc::ptr_eq(&previous, &score));
        assert!(score.as_ref() == &expected.render(w, h)?);
        assert!(score.pixels().any(|p| p[3] > 220));
        assert!(
            score
                .enumerate_pixels()
                .all(|(x, y, p)| (x < w / 2 && y < h / 4) || p[3] == 0)
        );
        println!(
            "{w}x{h} HUD RGBA8 {} -> {}",
            blake3::hash(previous.as_raw()),
            blake3::hash(score.as_raw())
        );

        for screen in [
            Screen::Playing,
            Screen::Paused,
            Screen::Victory,
            Screen::Start,
        ] {
            rt.change(screen);
            expected.screen = screen;
            assert_eq!(rt.model().tree(w, h), expected.tree(w, h));
            assert_eq!(rt.model(), expected);
            if screen != Screen::Playing {
                rt.step(sample("next"))?;
                assert_eq!(rt.model().tree(w, h)["focus"], 1);
                rt.step(sample("previous"))?;
                assert_eq!(rt.focus, 0);
            }
        }
        let menu = rt.model().tree(w, h);
        let start = menu["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["action"] == "start")
            .unwrap();
        assert_eq!(start["label"], "Rodada");
        let [x, y, a, b]: [f32; 4] = serde_json::from_value(start["rect"].clone())?;
        rt.step(DesktopInput {
            window: [w, h],
            click: Some([x + a / 2., y + b / 2.]),
            ..sample("")
        })?;
        assert_eq!(rt.screen, Screen::Playing);
        assert_eq!(rt.audio.metrics()["backend"], "silent");
    }
    Ok(())
}

#[test]
fn package_captions_follow_real_inputs_and_consumed_targets() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let spec = ronin_testkit::load(&root, "complete_run")?;
    let mut game = Game::open(&root, &spec.fixture, spec.seed)?;
    let intro = presentation(&game, Screen::Start);
    assert_eq!(intro.title.as_deref(), Some("Santuário do Ronin"));
    let tree = intro.tree(1280, 720);
    assert_eq!(tree["emblem"], "shrine");
    assert_eq!(tree["children"][0]["icon"], "inscription");
    let mut prompts = Vec::new();
    for input in spec.frames()? {
        game.step(&input)?;
        let m = gameplay_model(&game);
        if let Some(label) = &m.prompt
            && prompts.last() != Some(&label.text)
        {
            prompts.push(label.text.clone());
        }
        let (text, icon) = match game.tick() {
            1 => ("Encontre a chave", "pouch"),
            24 => ("Destranque o portão", "key"),
            62 => ("Atravesse o portão", "pouch"),
            157 => ("Abra o baú", "pouch"),
            248 => ("Leve o selo ao altar", "seal"),
            322 => ("O selo repousa no altar", "pouch"),
            _ => continue,
        };
        assert_eq!(m.objective.unwrap().text, text);
        assert_eq!(m.inventory.unwrap().icon.unwrap().id, icon);
        assert!(m.prompt.is_none());
    }
    assert_eq!(
        prompts,
        [
            "Pegar a chave",
            "Destrancar o portão",
            "Abrir o baú",
            "Entregar o selo"
        ]
    );
    assert_eq!(gameplay_model(&game).screen, Screen::Victory);
    let locked = ronin_testkit::load(&root, "locked_gate")?;
    let mut game = Game::open(&root, &locked.fixture, locked.seed)?;
    for frame in locked.frames()?.iter().take(10) {
        game.step(frame)?;
    }
    let locked = gameplay_model(&game);
    assert_eq!(locked.theme, Theme::Illustrated);
    assert!(locked.prompt.is_none());
    assert_eq!(locked.status, Some(Label::plain("O portão está trancado")));
    Ok(())
}

#[test]
fn optional_presentation_and_live_objective_are_independent_of_scene() -> Result<()> {
    let temp = Sandbox::new()?;
    let mut game = scoreboard(&temp.0)?;
    game.project.presentation = None;
    game.project.title = None;
    assert_eq!(gameplay_model(&game), Model::new(Screen::Playing));
    game.state.objective = Some("Volte ao porto".into());
    game.state.items.insert("luz".into(), 3);
    let m = gameplay_model(&game);
    assert_eq!(m.inventory, Some(Label::plain("luz × 3")));
    assert_eq!(m.objective, Some(Label::plain("Volte ao porto")));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lanterns");
    let mut game = Game::open(&root, "main", 48291)?;
    game.step(&InputFrame::default())?;
    let m = gameplay_model(&game);
    assert_eq!(m.theme, Theme::Minimal);
    assert_eq!(m.title.as_deref(), Some("A Vigília das Lanternas"));
    assert_eq!(m.objective.unwrap().text, game.state.objective.unwrap());
    assert!(m.inventory.is_none());
    Ok(())
}
