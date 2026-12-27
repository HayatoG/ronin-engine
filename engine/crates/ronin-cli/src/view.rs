use anyhow::{Result, ensure};
use clap::Args;
use ronin_core::InputFrame;
use ronin_game::Game;
use ronin_render::{Camera, Extractor, Renderer};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct View {
    #[arg(long)]
    scene: Option<String>,
    #[arg(long, default_value = "player")]
    camera: String,
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long, default_value_t = 720)]
    height: u32,
    #[arg(long)]
    no_shadows: bool,
    #[arg(long, conflicts_with = "scene")]
    scenario: Option<String>,
    #[arg(long)]
    seed: Option<u64>,
}
impl View {
    fn start(&self, root: &Path) -> Result<(Game, Vec<InputFrame>)> {
        ensure!(
            (32..=8192).contains(&self.width) && (32..=8192).contains(&self.height),
            "E_LIMIT: dimensions 32 to 8192"
        );
        let project = ronin_project::load(root)?;
        let spec = self
            .scenario
            .as_ref()
            .map(|s| ronin_testkit::load(root, s))
            .transpose()?;
        let seed = self
            .seed
            .or(spec.as_ref().map(|s| s.seed))
            .unwrap_or(project.seed);
        let scene = spec
            .as_ref()
            .map(|s| s.fixture.clone())
            .or_else(|| self.scene.clone())
            .unwrap_or_else(|| project.scene.clone());
        let frames = spec.map(|s| s.frames()).transpose()?.unwrap_or_default();
        let game = Game::from_project(root, project, &scene, seed)?;
        Ok((game, frames))
    }
}
#[derive(Args)]
pub struct Play {
    #[command(flatten)]
    view: View,
    /// Automatically close after this many presentations
    #[arg(long)]
    frames: Option<u64>,
}
impl Play {
    pub fn run(self, root: &Path) -> Result<Value> {
        ensure!(self.frames != Some(0), "E_USAGE: empty play duration");
        let (game, inputs) = self.view.start(root)?;
        let title = format!("Ronin · {}", game.project.id);
        let chase = RefCell::new(ronin_render::camera::Chase::default());
        chase.borrow_mut().tick(&game);
        let game = RefCell::new(game);
        let mut extractor = Extractor::default();
        ronin_platform::play(
            &title,
            self.view.width,
            self.view.height,
            self.frames,
            |input| {
                let mut g = game.borrow_mut();
                let action = inputs.get(g.tick() as usize).unwrap_or(input);
                g.step(action)?;
                chase.borrow_mut().tick(&g);
                Ok(())
            },
            |w, h, alpha| {
                let g = game.borrow();
                let camera = if matches!(self.view.camera.as_str(), "player" | "player_camera") {
                    chase.borrow_mut().view(&g, alpha, w, h)?
                } else {
                    Camera::game(&g, &self.view.camera, w, h)?
                };
                let mut frame = extractor.extract(&g, camera)?;
                frame.shadows = !self.view.no_shadows;
                Ok(frame)
            },
        )
    }
}
#[derive(Args)]
pub struct Capture {
    #[command(flatten)]
    view: View,
    #[arg(long, default_value_t = 0)]
    tick: u64,
    #[arg(long)]
    out: PathBuf,
}
impl Capture {
    pub fn run(self, root: &Path) -> Result<Value> {
        let (mut game, inputs) = self.view.start(root)?;
        ensure!(
            self.tick <= ronin_agent::MAX_TICKS
                && (inputs.is_empty() || self.tick <= inputs.len() as u64),
            "E_LIMIT: invalid capture tick"
        );
        let neutral = InputFrame::default();
        for tick in 0..self.tick {
            game.step(inputs.get(tick as usize).unwrap_or(&neutral))?;
        }
        let (w, h) = (self.view.width, self.view.height);
        let camera = Camera::game(&game, &self.view.camera, w, h)?;
        let mut frame = Extractor::default().extract(&game, camera)?;
        frame.shadows = !self.view.no_shadows;
        let mut renderer = Renderer::offscreen()?;
        renderer.draw(&frame, w, h)?;
        let mut capture = renderer.capture(&frame)?.finish(&renderer.device)?;
        capture.metadata["scene"] = json!(game.scene);
        capture.metadata["revision"] = json!(game.scene_revision);
        capture.metadata["digest"] = json!(game.sim.digest());
        let mut report = capture.save(&self.out)?;
        report["revision"] = json!(game.scene_revision);
        Ok(report)
    }
}
