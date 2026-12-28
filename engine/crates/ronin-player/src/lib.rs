//! Runtime desktop loop shared by installed games and ronin play.
mod presentation;
mod recording;
use anyhow::{Context, Result, ensure};
use clap::Args;
pub use presentation::{gameplay_model, presentation};
use recording::Recording;
use ronin_core::InputFrame;
use ronin_game::{Game, save};
use ronin_platform::DesktopInput;
use ronin_project::presentation::Message;
use ronin_render::{Camera, Extractor, Frame, camera::Chase};
use ronin_ui::{Model, Screen};
use serde_json::Value;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Args, Clone, Debug)]
pub struct Options {
    /// Read one logical InputFrame per tick from a JSON array.
    #[arg(long, value_name = "PATH")]
    pub inputs: Option<PathBuf>,
    /// Run without a window, renderer, input devices or audio.
    #[arg(long)]
    pub headless: bool,
    /// Record from tick zero. F8 marks the current tick in interactive play.
    #[arg(long, value_name = "PATH")]
    pub record: Option<PathBuf>,
    /// Add a marker after this simulation tick has completed.
    #[arg(long, value_name = "TICK")]
    pub mark_at: Option<u64>,
    /// Limit presented frames. In headless mode limit simulation ticks.
    #[arg(long)]
    pub frames: Option<u64>,
    /// Start directly in the game.
    #[arg(long)]
    pub auto_start: bool,
    /// Never attempt to open an audio device.
    #[arg(long)]
    pub silent: bool,
    #[arg(long, default_value_t = 1.)]
    pub ui_scale: f32,
    #[arg(long, default_value_t = 0.8)]
    pub effects_volume: f32,
    #[arg(long, default_value_t = 0.65)]
    pub ui_volume: f32,
    /// Override the per-user save path.
    #[arg(long)]
    pub save: Option<PathBuf>,
    #[arg(long)]
    pub load: bool,
    #[arg(long)]
    pub save_at: Option<u64>,
    #[arg(long)]
    pub expect_victory: bool,
}

pub struct Session {
    pub root: PathBuf,
    pub game: Game,
    pub inputs: Vec<InputFrame>,
    pub width: u32,
    pub height: u32,
    pub camera: String,
    pub shadows: bool,
    pub options: Options,
}

pub fn user_save(id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
        "E_ID: invalid project id"
    );
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("E_SAVE: missing home directory")
    };
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("E_SAVE: missing LOCALAPPDATA")?)
    } else {
        match std::env::var_os("XDG_DATA_HOME") {
            Some(path) => path.into(),
            None => home()?.join(".local/share"),
        }
    };
    Ok(base.join("Ronin").join(id).join("save.json"))
}

#[derive(Default)]
pub struct Interface {
    cache: Option<(Model, Arc<image::RgbaImage>)>,
}
impl Interface {
    pub fn paint(&mut self, model: Model, w: u32, h: u32, frame: &mut Frame) -> Result<()> {
        if let Some((old, pixels)) = &self.cache
            && old == &model
            && pixels.dimensions() == (w, h)
        {
            frame.overlay = Some(pixels.clone());
        } else {
            let pixels = Arc::new(model.render(w, h)?);
            frame.overlay = Some(pixels.clone());
            self.cache = Some((model, pixels));
        }
        Ok(())
    }
}

struct Runtime {
    session: Session,
    ui: Interface,
    screen: Screen,
    focus: usize,
    status: Option<(Message, u64, u16)>,
    previous: InputFrame,
    chase: Chase,
    extractor: Extractor,
    audio: ronin_audio::Mixer,
    path: PathBuf,
    saved: Value,
    loaded: Value,
    recording: Recording,
}

impl Runtime {
    fn new(mut s: Session) -> Result<Self> {
        let opt = &s.options;
        ensure!(
            (0.5..=2.).contains(&opt.ui_scale)
                && [opt.ui_volume, opt.effects_volume]
                    .iter()
                    .all(|v| (0.0..=1.).contains(v)),
            "E_USAGE: UI scale or volume outside range"
        );
        let path = opt
            .save
            .clone()
            .map_or_else(|| user_save(&s.game.project.id), Ok)?;
        let recording = Recording::start(&s, Some(&path))?;
        let mut loaded = Value::Null;
        if opt.load {
            (s.game, loaded) = save::read_with_report(&s.root, &path)?;
        }
        let mut chase = Chase::default();
        chase.tick(&s.game);
        let mut audio = ronin_audio::Mixer::new(opt.silent);
        audio.volumes(opt.effects_volume, opt.ui_volume);
        let screen = if opt.auto_start || opt.load || !s.inputs.is_empty() {
            Screen::Playing
        } else {
            Screen::Start
        };
        Ok(Self {
            session: s,
            screen,
            focus: 0,
            previous: Default::default(),
            status: None,
            chase,
            extractor: Default::default(),
            audio,
            ui: Default::default(),
            path,
            saved: Value::Null,
            loaded,
            recording,
        })
    }

    fn model(&self) -> Model {
        let mut model = presentation(&self.session.game, self.screen);
        model.focus = self.focus;
        model.scale = self.session.options.ui_scale;
        if let Some((message, tick, _)) = self.status
            && let Some(text) = self
                .session
                .game
                .project
                .presentation
                .as_ref()
                .and_then(|hud| hud.messages.get(&message))
        {
            model.status = Some(ronin_ui::Label::plain(
                text.replace("{tick}", &tick.to_string()),
            ));
        }
        model
    }
    fn notify(&mut self, message: Message, duration: u16) {
        self.status = Some((message, self.session.game.tick(), duration));
    }
    fn change(&mut self, screen: Screen) {
        self.screen = screen;
        self.focus = 0;
    }
    fn replace(&mut self, game: Game) {
        self.session.game = game;
        self.status = None;
        self.audio.reset();
        self.extractor = Extractor::default();
        self.chase = Chase::default();
        self.chase.tick(&self.session.game);
        self.change(if self.session.game.state.flags.victory {
            Screen::Victory
        } else {
            Screen::Playing
        });
    }
    fn save(&mut self) -> Result<()> {
        let parent = self.path.parent().context("E_SAVE: filename required")?;
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
        self.saved = save::write(&self.session.game, &self.path)?;
        self.notify(Message::Saved, 140);
        Ok(())
    }
    fn command(&mut self, action: &str) -> Result<bool> {
        if self.recording.active() && matches!(action, "restart" | "load") {
            // A load or restart would splice a different origin into the
            // stream. Keep the session and its accumulated input untouched.
            self.notify(Message::Recording, 150);
            return Ok(true);
        }
        self.audio.ui(action);
        match action {
            "quit" => return Ok(false),
            "pause" => self.change(Screen::Paused),
            "resume" | "start" => self.change(Screen::Playing),
            "restart" => {
                let old = &self.session.game;
                self.replace(Game::open(&self.session.root, &old.scene, old.seed)?);
            }
            "load" => match save::read_with_report(&self.session.root, &self.path) {
                Ok((game, info)) => {
                    let recovered = info["recovered"] == true;
                    self.loaded = info;
                    self.replace(game);
                    self.notify(
                        if recovered {
                            Message::Recovered
                        } else {
                            Message::Loaded
                        },
                        140,
                    );
                }
                Err(err) => {
                    eprintln!("{err:#}");
                    self.notify(Message::LoadFailed, 180);
                }
            },
            "save" => {
                if let Err(err) = self.save() {
                    eprintln!("{err:#}");
                    self.notify(Message::SaveFailed, 180);
                }
            }
            _ => {}
        }
        Ok(true)
    }
    fn step(&mut self, sample: DesktopInput) -> Result<bool> {
        if let Some((_, _, remaining)) = &mut self.status {
            *remaining -= 1;
            if *remaining == 0 {
                self.status = None;
            }
        }
        let pressed = sample.frame.edges(&self.previous).pressed;
        self.previous = sample.frame;
        let automated = !self.session.inputs.is_empty();
        if !automated {
            if sample.mark && self.recording.active() && self.screen != Screen::Start {
                self.recording.mark()?;
                self.notify(Message::Marked, 120);
            }
            if pressed.contains("pause") {
                return match self.screen {
                    Screen::Playing => self.command("pause"),
                    Screen::Paused => self.command("resume"),
                    _ => Ok(false),
                };
            }
            for key in ["restart", "save", "load"] {
                if pressed.contains(key) && (key != "save" || self.screen == Screen::Playing) {
                    return self.command(key);
                }
            }
            let step_once = self.screen == Screen::Paused && sample.step_once;
            if self.screen != Screen::Playing && !step_once {
                let model = self.model();
                let actions = model.actions();
                if actions.is_empty() {
                    return Ok(true);
                }
                if let Some([x, y]) = sample.click {
                    if let Some(index) = model.hit(sample.window[0], sample.window[1], x, y)
                        && let Some(action) = actions.get(index)
                    {
                        return self.command(action);
                    }
                    return Ok(true);
                }
                if pressed.contains("next") || pressed.contains("previous") {
                    let step = if pressed.contains("previous") {
                        actions.len() - 1
                    } else {
                        1
                    };
                    self.focus = (self.focus + step) % actions.len();
                    self.audio.ui("focus");
                }
                if pressed.contains("confirm") || pressed.contains("interact") {
                    return self.command(actions[self.focus]);
                }
                return Ok(true);
            }
        }
        let game = &mut self.session.game;
        let index = game.tick() as usize;
        if automated && index >= self.session.inputs.len() {
            return Ok(false);
        }
        // A held menu key (notably Escape during a paused single step)
        // must not become a gameplay action. Preserve previous for UI edges.
        let mut manual;
        let input = if let Some(input) = self.session.inputs.get(index) {
            input
        } else {
            manual = self.previous.clone();
            manual
                .held
                .retain(|key| !matches!(key.as_str(), "pause" | "save" | "load" | "restart"));
            &manual
        };
        self.recording.step(input, game)?;
        self.chase.tick(game);
        self.audio.tick(
            game.tick(),
            game.sim.presentation(),
            game.state.position,
            game.state.yaw,
        );
        let victory = game.state.flags.victory;
        if self.session.options.save_at == Some(game.tick()) {
            self.save()?;
        }
        if victory {
            self.change(Screen::Victory);
        }
        Ok(!automated || index + 1 < self.session.inputs.len())
    }
    fn frame(&mut self, w: u32, h: u32, alpha: f32) -> Result<Frame> {
        let game = &self.session.game;
        let camera = if matches!(self.session.camera.as_str(), "player" | "player_camera") {
            self.chase.view(game, alpha, w, h)?
        } else {
            Camera::game(game, &self.session.camera, w, h)?
        };
        let mut frame = self.extractor.extract(game, camera)?;
        frame.shadows = self.session.shadows;
        self.ui.paint(self.model(), w, h, &mut frame)?;
        Ok(frame)
    }
}

pub fn play(mut session: Session) -> Result<Value> {
    if let Some(path) = &session.options.inputs {
        ensure!(
            session.inputs.is_empty(),
            "E_USAGE: choose --inputs or a scenario"
        );
        session.inputs = load_inputs(path)?;
    }
    if session.options.headless {
        return recording::headless(session);
    }
    let (width, height, limit) = (session.width, session.height, session.options.frames);
    let runtime = Runtime::new(session)?;
    let project = &runtime.session.game.project;
    let title = project.title.as_ref().unwrap_or(&project.id).clone();
    let rt = RefCell::new(runtime);
    let report = ronin_platform::play(
        &title,
        width,
        height,
        limit,
        |input| rt.borrow_mut().step(input),
        |w, h, a| rt.borrow_mut().frame(w, h, a),
    );
    let mut rt = rt.into_inner();
    // Preserve the completed prefix even on a display or victory-check failure.
    let record = rt.recording.finish()?;
    let mut report = report?;
    let game = &rt.session.game;
    ensure!(
        !rt.session.options.expect_victory || game.state.flags.victory,
        "E_VICTORY: reached tick {}",
        game.tick()
    );
    if let Some(record) = record {
        report["record"] = record;
    }
    report["game"] = game.snapshot();
    report["audio"] = rt.audio.metrics();
    report["hud"] = rt.model().tree(
        report["width"].as_u64().unwrap_or(width as u64) as u32,
        report["height"].as_u64().unwrap_or(height as u64) as u32,
    );
    report["save"] = rt.saved;
    report["load"] = rt.loaded;
    Ok(report)
}

pub fn load_inputs(path: &Path) -> Result<Vec<InputFrame>> {
    ensure!(
        path.metadata()?.len() <= 16 * 1024 * 1024,
        "E_LIMIT: input file"
    );
    let frames: Vec<InputFrame> = serde_json::from_slice(&std::fs::read(path)?)?;
    ensure!(
        !frames.is_empty() && frames.len() as u64 <= ronin_replay::MAX_TICKS,
        "E_LIMIT: input count"
    );
    for f in &frames {
        f.validate()?;
    }
    Ok(frames)
}

#[cfg(test)]
mod tests;
