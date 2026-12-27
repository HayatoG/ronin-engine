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
    /// Reproduce inputs and check digests before extracting the requested frame
    #[arg(long,conflicts_with_all=["scene","scenario","seed"])]
    replay: Option<PathBuf>,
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
        if let Some(path) = self.replay {
            let game = ronin_replay::Replay::read(&path)?.seek(root, self.tick, false)?;
            let (w, h) = (self.view.width, self.view.height);
            ensure!(
                (32..=8192).contains(&w) && (32..=8192).contains(&h),
                "E_LIMIT: dimensions"
            );
            return save(
                &game,
                &self.view.camera,
                w,
                h,
                !self.view.no_shadows,
                !self.no_ui,
                &self.out,
            );
        }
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
        save(
            &game,
            &self.view.camera,
            self.view.width,
            self.view.height,
            !self.view.no_shadows,
            !self.no_ui,
            &self.out,
        )
    }
}
pub fn live(game: &Game, root: &Path, a: &Value) -> Result<Value> {
    let w = a["width"].as_u64().unwrap_or(960);
    let h = a["height"].as_u64().unwrap_or(540);
    ensure!(
        (32..=4096).contains(&w) && (32..=4096).contains(&h),
        "E_LIMIT: image"
    );
    let mut dir = root.to_owned();
    for key in [".ronin", "runs"] {
        dir.push(key);
        if let Err(e) = std::fs::create_dir(&dir)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        ensure!(
            std::fs::symlink_metadata(&dir)?.is_dir(),
            "E_PATH: capture folder"
        );
    }
    let dest = dir.join(a["request_id"].as_str().unwrap());
    ensure!(!dest.try_exists()?, "E_CONFLICT: choose a fresh capture ID");
    let temp = tempfile::tempdir_in(&dir)?;
    let mut report = save(
        game,
        a["camera"].as_str().unwrap_or("player"),
        w as u32,
        h as u32,
        true,
        true,
        &temp.path().join("frame.png"),
    )?;
    for item in report["artifacts"].as_array_mut().unwrap() {
        let local = dest.join(Path::new(item.as_str().unwrap()).file_name().unwrap());
        *item = json!(local.strip_prefix(root)?);
    }
    std::fs::rename(temp.path(), dest)?;
    Ok(report)
}
fn save(
    game: &Game,
    name: &str,
    w: u32,
    h: u32,
    shadows: bool,
    ui: bool,
    out: &Path,
) -> Result<Value> {
    let camera = Camera::game(game, name, w, h)?;
    let mut frame = Extractor::default().extract(game, camera)?;
    frame.shadows = shadows;
    let screen = if game.state.flags.victory {
        ronin_ui::Screen::Victory
    } else {
        ronin_ui::Screen::Playing
    };
    let model = ronin_ui::Model::game(game, screen);
    if ui {
        ronin_player::Interface::default().paint(model.clone(), w, h, &mut frame)?;
    }
    let mut renderer = Renderer::offscreen()?;
    renderer.draw(&frame, w, h)?;
    let mut capture = renderer.capture(&frame)?.finish(&renderer.device)?;
    if ui {
        capture.metadata["hud"] = model.tree(w, h);
    }
    capture.metadata["scene"] = json!(game.scene);
    capture.metadata["revision"] = json!(game.scene_revision);
    capture.metadata["digest"] = json!(game.sim.digest());
    let mut report = capture.save(out)?;
    report["revision"] = json!(game.scene_revision);
    Ok(report)
}
