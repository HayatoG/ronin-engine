use anyhow::{Context, Result, ensure};
use clap::Parser;
use ronin_game::Game;
use ronin_player::{Options, Session};
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(name = "ronin-player", about = "Run a local game", version)]
struct Launch {
    /// Game content. Defaults to Content next to the executable.
    #[arg(long)]
    root: Option<PathBuf>,
    #[arg(long)]
    scene: Option<String>,
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long)]
    inputs: Option<PathBuf>,
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long, default_value_t = 720)]
    height: u32,
    #[arg(long)]
    no_shadows: bool,
    #[arg(long)]
    headless: bool,
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    options: Options,
}

fn run(cli: Launch) -> Result<Value> {
    let root = match cli.root {
        Some(dir) => dir,
        None => std::env::current_exe()?
            .parent()
            .context("E_PATH: executable")?
            .join("Content"),
    };
    let project = ronin_project::load_runtime(&root)?;
    let scene = cli.scene.unwrap_or_else(|| project.scene.clone());
    let seed = cli.seed.unwrap_or(project.seed);
    let game = Game::from_project(&root, project, &scene, seed)?;
    let inputs = cli
        .inputs
        .as_deref()
        .map(ronin_player::load_inputs)
        .transpose()?
        .unwrap_or_default();
    if cli.headless {
        let mut game = game;
        let project_id = game.project.id.clone();
        let path = || {
            cli.options
                .save
                .clone()
                .map_or_else(|| ronin_player::user_save(&project_id), Ok)
        };
        if cli.options.load {
            game = ronin_game::save::read(&root, &path()?)?;
        }
        for frame in inputs.iter().skip(game.tick() as usize) {
            game.step(frame)?;
            if cli.options.save_at == Some(game.tick()) {
                let file = path()?;
                if let Some(folder) = file.parent()
                    && !folder.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(folder)?;
                }
                ronin_game::save::write(&game, &file)?;
            }
        }
        ensure!(
            !cli.options.expect_victory || game.state.flags.victory,
            "E_VICTORY"
        );
        return Ok(json!({"ok":true,"game":game.snapshot(),"mode":"headless"}));
    }
    ronin_player::play(Session {
        root,
        game,
        inputs,
        width: cli.width,
        height: cli.height,
        camera: "player".into(),
        shadows: !cli.no_shadows,
        options: cli.options,
    })
}

fn main() -> ExitCode {
    let cli = Launch::parse();
    let machine = cli.json;
    match run(cli) {
        Ok(v) => {
            if machine {
                println!("{v}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if machine {
                println!("{}", json!({"ok":false,"error":format!("{e:#}")}));
            } else {
                eprintln!("{e:#}");
            }
            ExitCode::FAILURE
        }
    }
}
