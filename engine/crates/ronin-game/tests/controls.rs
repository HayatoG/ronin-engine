use anyhow::Result;
use ronin_core::InputFrame;
use ronin_game::Game;
use std::path::Path;

#[test]
fn far_inputs_do_not_grant_progress() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let mut game = Game::open(&root, "courtyard", 48291)?;
    let input = InputFrame {
        held: ["interact".into()].into(),
        ..Default::default()
    };
    game.step(&input)?;
    assert!(game.state.events.iter().any(|e| e == "interaction_denied"));
    game.step(&input)?;
    assert!(game.state.events.is_empty());
    assert_eq!(game.state.inventory.key, 0);
    assert!(!game.state.flags.gate_open);
    assert!(!game.state.flags.victory);
    Ok(())
}
