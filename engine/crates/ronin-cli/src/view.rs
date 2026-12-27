use anyhow::{Result, ensure};
use clap::Args;
use ronin_core::InputFrame;
use ronin_game::Game;
use ronin_render::{Camera, Extractor, Renderer};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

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
        ronin_agent::scripts::refresh(root, false)?;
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
    #[command(flatten)]
    options: ronin_player::Options,
}
impl Play {
    pub fn run(self, root: &Path) -> Result<Value> {
        let (game, inputs) = self.view.start(root)?;
        ronin_player::play(ronin_player::Session {
            root: root.to_owned(),
            game,
            inputs,
            width: self.view.width,
            height: self.view.height,
            camera: self.view.camera,
            shadows: !self.view.no_shadows,
            options: self.options,
        })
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
    #[arg(long)]
    no_ui: bool,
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
        let screen = if game.state.flags.victory {
            ronin_ui::Screen::Victory
        } else {
            ronin_ui::Screen::Playing
        };
        let model = ronin_ui::Model::game(&game, screen);
        if !self.no_ui {
            ronin_player::Interface::default().paint(model.clone(), w, h, &mut frame)?;
        }
        let mut renderer = Renderer::offscreen()?;
        renderer.draw(&frame, w, h)?;
        let mut capture = renderer.capture(&frame)?.finish(&renderer.device)?;
        if !self.no_ui {
            capture.metadata["hud"] = model.tree(w, h);
        }
        capture.metadata["scene"] = json!(game.scene);
        capture.metadata["revision"] = json!(game.scene_revision);
        capture.metadata["digest"] = json!(game.sim.digest());
        let mut report = capture.save(&self.out)?;
        report["revision"] = json!(game.scene_revision);
        Ok(report)
    }
}
