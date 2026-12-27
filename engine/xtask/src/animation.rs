use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_game::Game;
use ronin_render::{Camera, Extractor, Renderer, camera::Chase, skinning};
use serde_json::{Value, json};
use std::path::Path;

pub fn verify() -> Result<Value> {
    let root = Path::new("examples/courtyard");
    let run = ronin_testkit::load(root, "complete_run")?;
    let mut game = Game::open(root, &run.fixture, run.seed)?;
    let mut renderer = Renderer::offscreen()?;
    let analytic = skinning::verify(&renderer, &game.project.assets["hero"].bundle)?;
    let bundle = &game.project.assets["ronin"].bundle;
    let avatar = skinning::verify(&renderer, bundle)?;
    let head = bundle
        .nodes
        .iter()
        .position(|n| n.id == "Head")
        .context("E_HEAD")?;
    let hat = bundle
        .nodes
        .iter()
        .position(|n| n.id == "Helmet")
        .context("E_HAT")?;
    ensure!(bundle.nodes[hat].parent == Some(head), "E_ATTACHMENT");
    let relative = |pose: &[[f32; 16]]| {
        Mat4::from_cols_array(&pose[head]).inverse() * Mat4::from_cols_array(&pose[hat])
    };
    let rest = relative(&game.project.assets["ronin"].cpu.rest_world);
    let mut chase = Chase::default();
    chase.tick(&game);
    let mut extractor = Extractor::default();
    let mut feet = Vec::new();
    let mut visible = Vec::new();
    let mut shortest = f32::MAX;
    let (w, h) = (960, 540);
    for input in run.frames()? {
        game.step(&input)?;
        let tick = game.tick();
        let state = game.sim.digest().to_owned();
        let pose = game
            .state
            .locomotion
            .pose(&game.project.assets["ronin"].bundle, tick)?;
        ensure!(
            rest.abs_diff_eq(relative(&pose.matrices), 1e-5),
            "E_ATTACHMENT: tick {tick}"
        );
        for marker in game.sim.presentation() {
            if marker.name.starts_with("foot_") {
                ensure!(!feet.contains(&tick), "E_DOUBLE_MARKER");
                feet.push(tick);
            }
        }
        chase.tick(&game);
        let pivot = Vec3::from_array(game.state.position) + Vec3::Y * 1.34;
        let capture = Camera::game(&game, "player", w, h)?;
        for camera in [
            capture,
            chase.view(&game, 0.25, w, h)?,
            chase.view(&game, 0.75, w, h)?,
        ] {
            let direction = (camera.eye - pivot).normalize_or_zero();
            ensure!(
                game.level.visible(
                    pivot.to_array(),
                    (camera.eye + direction * 0.015).to_array(),
                    ""
                )?,
                "E_CAMERA: tick {tick}"
            );
            shortest = shortest.min(camera.eye.distance(pivot));
        }
        ensure!(game.sim.digest() == state, "E_VISUAL_SIDE_EFFECT");
        if [10, 92, 155, 184, 245, 284, 330].contains(&tick) {
            let frame = extractor.extract(&game, capture)?;
            renderer.draw(&frame, w, h)?;
            let pixels = renderer.capture(&frame)?.finish(&renderer.device)?;
            let count = |name: &str| {
                frame
                    .ids
                    .iter()
                    .find(|(_, s)| *s == name)
                    .and_then(|(id, _)| pixels.metadata["pixels"][id.to_string()].as_u64())
                    .unwrap_or(0)
            };
            ensure!(count("player") > 500, "E_CAMERA: hero hidden {tick}");
            if tick == 184 {
                ensure!(
                    count("reward_chest") > 250,
                    "E_CAMERA: missing chest after passage"
                );
            }
            visible.push(json!({"tick":tick,"eye":capture.eye.to_array(),"player_pixels":count("player"),
                "chest_pixels":count("reward_chest"),"weight":game.state.locomotion.weight(),"buffers":pixels.metadata["buffers_blake3"]}));
            pixels.save(&Path::new("target/animation").join(format!("tick-{tick}.png")))?;
        }
    }
    ensure!(
        game.state.flags.victory
            && game.state.flags.crossed
            && game.state.lid_phase() == 1.
            && feet.len() >= 8,
        "E_ANIMATION: incomplete journey"
    );
    Ok(
        json!({"ok":true,"reference":analytic,"avatar":avatar,"views":visible,"markers":feet,
        "ticks":game.tick(),"min_boom_m":shortest,"live_swap":crate::live_swap::verify()?}),
    )
}
