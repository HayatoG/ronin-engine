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
struct Source {
    /// Reproduce inputs and check digests before extracting the requested frame
    #[arg(long,conflicts_with_all=["scene","scenario","seed"])]
    replay: Option<PathBuf>,
    #[command(flatten)]
    view: View,
    /// Free camera location in metres, e.g. --eye=0,1.6,-1.5
    #[arg(long,value_parser=xyz,allow_hyphen_values=true,requires="target")]
    eye: Option<[f32; 3]>,
    /// Free camera aim point, e.g. --target=0,0.58,-6
    #[arg(long,value_parser=xyz,allow_hyphen_values=true,requires="eye")]
    target: Option<[f32; 3]>,
}
fn xyz(s: &str) -> Result<[f32; 3], String> {
    s.split(',')
        .map(|x| x.parse::<f32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "expected x,y,z".into())
}

struct Lens {
    camera: Camera,
    w: u32,
    h: u32,
    shadows: bool,
}
impl Source {
    fn lens(&self, game: &Game) -> Result<Lens> {
        let v = &self.view;
        let (w, h) = (v.width, v.height);
        Ok(Lens {
            camera: Camera::named(game, &v.camera, w, h, self.eye, self.target)?,
            w,
            h,
            shadows: !v.no_shadows,
        })
    }
    fn visit(
        &self,
        root: &Path,
        ticks: &[u64],
        mut f: impl FnMut(&Game, Lens, u64) -> Result<Value>,
    ) -> Result<Value> {
        ensure!(
            !ticks.is_empty() && ticks.windows(2).all(|pair| pair[0] < pair[1]),
            "E_INPUT: increasing ticks required"
        );
        let last = *ticks.last().unwrap();
        ensure!(last <= ronin_agent::MAX_TICKS, "E_LIMIT: ticks");
        let replay = self
            .replay
            .as_deref()
            .map(ronin_replay::Replay::read)
            .transpose()?;
        let (mut game, inputs) = if let Some(tape) = &replay {
            ensure!(
                last <= tape.inputs.len() as u64,
                "E_REPLAY_SEQUENCE: tick {last}"
            );
            (tape.start(root, false)?, vec![])
        } else {
            self.view.start(root)?
        };
        ensure!(
            self.view.scenario.is_none() || last <= inputs.len() as u64,
            "E_LIMIT: scenario length"
        );
        let mut current = 0;
        let mut result = Value::Null;
        let neutral = InputFrame::default();
        for &tick in ticks {
            while current < tick {
                current += 1;
                if let Some(tape) = &replay {
                    tape.advance(root, &mut game, current, false)?
                } else {
                    game.step(inputs.get(current as usize - 1).unwrap_or(&neutral))?
                }
            }
            result = f(&game, self.lens(&game)?, tick)?;
        }
        Ok(result)
    }
}

#[derive(Args)]
pub struct Capture {
    #[command(flatten)]
    source: Source,
    #[arg(long, default_value_t = 0)]
    tick: u64,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    no_ui: bool,
}
impl Capture {
    pub fn run(self, root: &Path) -> Result<Value> {
        self.source.visit(root, &[self.tick], |game, lens, tick| {
            let mut c = lens.render(game, !self.no_ui, &mut Renderer::offscreen()?)?;
            c.metadata["tick"] = json!(tick);
            c.save(&self.out)
        })
    }
}
#[derive(Args)]
pub struct Sheet {
    #[command(flatten)]
    source: Source,
    #[arg(long, value_delimiter = ',', required = true)]
    ticks: Vec<u64>,
    #[arg(long, default_value_t = 2)]
    columns: u32,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    no_ui: bool,
}
impl Sheet {
    pub fn run(self, root: &Path) -> Result<Value> {
        let v = &self.source.view;
        ensure!(
            (1..=64).contains(&self.ticks.len())
                && (1..=16).contains(&self.columns)
                && u64::from(v.width) * u64::from(v.height) <= 16_777_216 / self.ticks.len() as u64,
            "E_LIMIT: contact sheet"
        );
        let mut renderer = Renderer::offscreen()?;
        let mut frames = vec![];
        self.source.visit(root, &self.ticks, |game, lens, tick| {
            let mut c = lens.render(game, !self.no_ui, &mut renderer)?;
            c.metadata["tick"] = json!(tick);
            frames.push(c);
            Ok(Value::Null)
        })?;
        ronin_render::images::sheet(&frames, self.columns, &self.out)
    }
}
#[derive(Args)]
pub struct Observe {
    #[command(flatten)]
    source: Source,
    #[arg(long, default_value_t = 0)]
    tick: u64,
    #[arg(long)]
    entity: Option<String>,
    /// Verify visible pixels via the object-ID buffer
    #[arg(long)]
    gpu: bool,
    /// Return entity origins in the box minX,minY,minZ,maxX,maxY,maxZ (metres)
    #[arg(long)]
    region: Option<String>,
    #[arg(long, default_value_t = 0)]
    offset: u64,
    #[arg(long, default_value_t = 20)]
    limit: u64,
}
impl Observe {
    pub fn run(self, root: &Path) -> Result<Value> {
        self.source.visit(root, &[self.tick], |game, lens, tick| {
            let mut out = lens.observe(
                game,
                self.entity.as_deref(),
                self.gpu,
                self.offset,
                self.limit,
            )?;
            out["tick"] = json!(tick);
            if let Some(s) = self.region.as_ref() {
                let region = serde_json::from_str(&format!("[{s}]"))
                    .map_err(|_| anyhow::anyhow!("E_INPUT: expected min x,y,z and max x,y,z"))?;
                out["region"] =
                    ronin_agent::observe::region(game, region, self.offset, self.limit)?;
            }
            Ok(out)
        })
    }
}

fn model(game: &Game) -> ronin_ui::Model {
    ronin_ui::Model::game(
        game,
        if game.state.flags.victory {
            ronin_ui::Screen::Victory
        } else {
            ronin_ui::Screen::Playing
        },
    )
}
impl Lens {
    fn observe(
        &self,
        game: &Game,
        entity: Option<&str>,
        gpu: bool,
        offset: u64,
        limit: u64,
    ) -> Result<Value> {
        let Self { camera, w, h, .. } = *self;
        let mut report =
            ronin_render::spatial::analyze(game, camera, w, h, &model(game).tree(w, h), entity)?;
        report["revision"] = json!(game.scene_revision);
        report["camera"] = json!({"eye":camera.eye.to_array(),"target":camera.target.to_array(),"view_projection_columns":camera.view_proj.to_cols_array(),"orthographic":camera.orthographic,"width":w,"height":h});
        if gpu {
            let c = self.render(game, false, &mut Renderer::offscreen()?)?;
            let mut data = json!({"backend":c.metadata["renderer"]["backend"],"visible_ids":c.metadata["visible_ids"]});
            ronin_agent::observe::page(&mut data, "visible_ids", offset, limit)?;
            if let Some(id) = entity {
                data["target"] = c.visibility(id);
            }
            data["entities"] = Value::Array(
                data["visible_ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|i| c.metadata["entities"][i.to_string()].clone())
                    .collect(),
            );
            report["raster"] = data;
        }
        Ok(report)
    }
    fn render(
        &self,
        game: &Game,
        ui: bool,
        renderer: &mut Renderer,
    ) -> Result<ronin_render::Capture> {
        let Self {
            camera,
            w,
            h,
            shadows,
        } = *self;
        let mut frame = Extractor::default().extract(game, camera)?;
        frame.shadows = shadows;
        let model = model(game);
        if ui {
            ronin_player::Interface::default().paint(model.clone(), w, h, &mut frame)?;
        }
        renderer.draw(&frame, w, h)?;
        let mut capture = renderer.capture(&frame)?.finish(&renderer.device)?;
        if ui {
            capture.metadata["hud"] = model.tree(w, h);
        }
        capture.metadata["scene"] = json!(game.scene);
        capture.metadata["revision"] = json!(game.scene_revision);
        capture.metadata["digest"] = json!(game.sim.digest());
        Ok(capture)
    }
}
pub fn live(game: &Game, root: &Path, a: &Value) -> Result<Value> {
    let w = a["width"].as_u64().unwrap_or(960);
    let h = a["height"].as_u64().unwrap_or(540);
    ensure!(
        (32..=4096).contains(&w) && (32..=4096).contains(&h),
        "E_LIMIT: image"
    );
    let (w, h) = (w as u32, h as u32);
    let camera = Camera::named(
        game,
        a["camera"].as_str().unwrap_or("player"),
        w,
        h,
        serde_json::from_value(a["eye"].clone())?,
        serde_json::from_value(a["target"].clone())?,
    )?;
    let lens = Lens {
        camera,
        w,
        h,
        shadows: true,
    };
    if a["_observe"] == true {
        return lens.observe(
            game,
            a["entity"].as_str(),
            a["gpu"] == true,
            a["offset"].as_u64().unwrap_or(0),
            a["limit"].as_u64().unwrap_or(20),
        );
    }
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
    let mut report = lens
        .render(game, true, &mut Renderer::offscreen()?)?
        .save(&temp.path().join("frame.png"))?;
    for item in report["artifacts"].as_array_mut().unwrap() {
        let local = dest.join(Path::new(item.as_str().unwrap()).file_name().unwrap());
        *item = json!(local.strip_prefix(root)?);
    }
    std::fs::rename(temp.path(), dest)?;
    Ok(report)
}
