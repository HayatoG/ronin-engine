//! Record a wide-gate input trace before replay on any other geometry.
use anyhow::{Result, ensure};
use ronin_core::InputFrame;
use ronin_game::Game;
use serde_json::json;
use std::path::Path;
fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let mut g = Game::open(&root, "courtyard", 48291)?;
    let mut inputs = vec![];
    let mut frame = InputFrame::default();
    for tick in 1..=360 {
        let changes = &[
            (1, "move_y", 1),
            (24, "interact", 1),
            (25, "interact", 0),
            (61, "move_y", 0),
            (62, "interact", 1),
            (63, "interact", 0),
            (126, "move_y", 1),
            (246, "move_y", 0),
            (248, "interact", 1),
            (249, "interact", 0),
            (260, "move_x", 1),
            (320, "move_x", 0),
            (322, "interact", 1),
            (323, "interact", 0),
        ];
        for &(_, action, value) in changes.iter().filter(|(t, _, _)| *t == tick) {
            inputs.push(json!({"tick":tick,"action":action,"value":value}));
            match action {
                "interact" => {
                    if value == 1 {
                        frame.held.insert("interact".into());
                    } else {
                        frame.held.clear();
                    }
                }
                "move_x" => frame.movement[0] = value as f32,
                "move_y" => frame.movement[1] = value as f32,
                _ => unreachable!(),
            }
        }
        g.step(&frame)?;
        if tick % 30 == 0 || !g.state.events.is_empty() {
            eprintln!(
                "{tick}: {:?} {:?} {:?} {:?}",
                g.state.position, g.state.events, g.state.target, g.state.contacts
            );
        }
    }
    ensure!(g.state.flags.victory, "E_ROUTE: no victory");
    println!("{}", serde_json::to_string_pretty(&inputs)?);
    Ok(())
}
