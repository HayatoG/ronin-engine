//! The standalone fixture is created by ci/scenes.py from an isolated game copy.
use anyhow::Result;
use ronin_game::{Game, save};
use std::{env, fs, path::PathBuf};

#[test]
#[ignore = "run python3 ci/scenes.py after building ronin and ronin-player"]
fn installed_game_prepares_atomically() -> Result<()> {
    let root = PathBuf::from(env::var_os("RONIN_TEST_CONTENT").expect("see ci/scenes.py"));
    let temp = tempfile::tempdir()?;
    let slot = temp.path().join("slot.json");
    let mut game = Game::open(&root, "village", 48291)?;
    game.step(&Default::default())?;
    save::write(&game, &slot)?;
    let bytes = fs::read(&slot)?;
    let before = game.snapshot();
    let pending = game.prepare_transition("enter")?;
    assert_eq!(pending.destination(), "house");
    pending.cancel();
    assert_eq!(game.snapshot(), before);
    assert!(game.prepare_transition("unknown").is_err());
    for path in ["scenes/house.scene.json", "assets/runtime/loto/model.glb"] {
        let file = root.join(path);
        let hidden = file.with_extension("withheld");
        fs::rename(&file, &hidden)?;
        let refused = game.prepare_transition("enter").is_err();
        fs::rename(&hidden, &file)?;
        assert!(refused, "load with missing {path}");
        assert_eq!(game.snapshot(), before);
        assert_eq!(fs::read(&slot)?, bytes);
        assert_eq!(save::read(&root, &slot)?.snapshot(), before);
    }
    let counts = |game: &Game| game.world().query("Transform").unwrap().len();
    let initial = counts(&game);
    let mut house_count = None;
    for _ in 0..10 {
        for (action, name, x) in [("enter", "house", 1.), ("leave", "village", -1.)] {
            let tick = game.tick();
            let released = game
                .project
                .assets
                .values()
                .map(|asset| {
                    (
                        std::sync::Arc::downgrade(&asset.cpu),
                        std::sync::Arc::downgrade(&asset.bundle),
                    )
                })
                .collect::<Vec<_>>();
            game.prepare_transition(action)?.activate();
            assert!(
                released
                    .iter()
                    .all(|(cpu, bundle)| cpu.upgrade().is_none() && bundle.upgrade().is_none())
            );
            assert_eq!(game.scene, name);
            assert_eq!(game.tick(), tick);
            assert_eq!(game.state.position[0], x);
            assert_eq!(game.position("player")?[0], x);
            assert_eq!(game.state.items.get("ticket"), Some(&1));
            assert!(game.state.events.is_empty());
            assert!(game.sim.presentation().is_empty());
            let n = counts(&game);
            if name == "house" {
                assert_eq!(*house_count.get_or_insert(n), n);
            } else {
                assert_eq!(initial, n);
            }
            save::write(&game, &slot)?;
            assert_eq!(save::read(&root, &slot)?.snapshot(), game.snapshot());
            game.step(&Default::default())?;
        }
    }
    Ok(())
}
