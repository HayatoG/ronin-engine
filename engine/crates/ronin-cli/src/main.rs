mod view;
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use ronin_agent::{
    self as agent, SEED,
    author::{self, Mode},
};
use serde_json::Value;
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(name = "ronin", version, about = "Build and run local Ronin projects")]
struct Cli {
    /// Compact machine-readable output
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    action: Action,
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
}
#[derive(Subcommand)]
enum Action {
    /// List available operations, profiles and limits
    Capabilities,
    /// Validate a batch in a private directory and show its diff
    Plan(BatchPath),
    /// Apply a batch with an expected revision
    Apply(BatchPath),
    /// Restore the previous authored documents
    Undo(History),
    /// Reapply the last undone batch
    Redo(History),
    /// Native Forge operations in the current project
    Forge {
        #[command(subcommand)]
        operation: Forge,
    },

    /// Type-check and compile a new script revision
    Compile,
    /// Run a precompiled scenario in a restricted local process
    Sandbox {
        #[arg(long)]
        scenario: String,
    },
    #[command(hide = true)]
    SandboxChild {
        #[arg(long)]
        scenario: String,
    },
    /// Generate a project inside a fresh directory
    New {
        path: PathBuf,
        #[arg(long, default_value = "empty")]
        template: String,
    },
    /// Check a project, its sources, all scenes and runtime references
    Check,
    /// Query the initial world or one persistent entity
    Inspect {
        #[arg(long, conflicts_with = "component")]
        scene: Option<String>,
        #[arg(long)]
        entity: Option<String>,
        /// Describe a registered component and its editable fields
        #[arg(long, conflicts_with = "entity")]
        component: Option<String>,
        #[arg(long,default_value_t=SEED)]
        seed: u64,
    },
    /// Play a scene on the desktop
    Play(view::Play),
    /// Capture color, depth, object IDs and camera metadata offscreen
    Capture(view::Capture),
    /// Evaluate an input-only scenario from tests/
    Test {
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        headless: bool,
    },
    /// Step a game or the reference world without opening devices
    Simulate {
        #[arg(long,conflicts_with_all=["ticks","input"])]
        scenario: Option<String>,
        #[arg(long)]
        ticks: Option<u64>,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        input: Option<PathBuf>,
        #[arg(long)]
        headless: bool,
    },
}

#[derive(clap::Args)]
struct BatchPath {
    /// Path to a JSON envelope or - for stdin
    #[arg(long)]
    batch: PathBuf,
}
#[derive(clap::Args)]
struct History {
    #[arg(long)]
    expected_revision: String,
    #[arg(long)]
    request_id: String,
}
#[derive(Subcommand)]
enum Forge {
    /// Read parameters, revision and operations enabled for an asset
    Inspect {
        #[arg(long)]
        asset: String,
    },
    /// Apply one or more Forge operations
    Apply(BatchPath),
}

fn run(root: &std::path::Path, action: Action) -> Result<Value> {
    match action {
        Action::Plan(path) => author::apply(root, Mode::Plan, author::read(&path.batch)?, false),
        Action::Apply(path) => author::apply(root, Mode::Apply, author::read(&path.batch)?, false),
        Action::Undo(h) => author::history(root, Mode::Undo, h.expected_revision, h.request_id),
        Action::Redo(h) => author::history(root, Mode::Redo, h.expected_revision, h.request_id),
        Action::Forge { operation } => match operation {
            Forge::Inspect { asset } => author::inspect(root, &asset),
            Forge::Apply(path) => {
                author::apply(root, Mode::Apply, author::read(&path.batch)?, true)
            }
        },
        Action::New { path, template } => agent::project::create(&root.join(path), &template),
        Action::Play(p) => p.run(root),
        Action::Capture(c) => c.run(root),
        Action::Check => agent::project::check(root),
        Action::Sandbox { scenario } => agent::isolation::run(root, &scenario),
        Action::SandboxChild { scenario } => {
            agent::isolation::check_child(root)?;
            let plan =
                ronin_testkit::load(root, &scenario).context("E_SCENARIO: isolated inputs")?;
            let project =
                ronin_project::load_runtime(root).context("E_PROJECT: isolated runtime")?;
            let game = ronin_game::Game::from_project(root, project, &plan.fixture, plan.seed)
                .context("E_GAME: isolated scene")?;
            Ok(ronin_testkit::Run::execute(game, &plan)?.report)
        }
        Action::Compile => agent::scripts::refresh(root, true),
        Action::Capabilities => Ok(agent::capabilities()),
        Action::Inspect {
            entity,
            scene,
            seed,
            component,
        } => match component {
            Some(name) => agent::component(&name),
            None if scene.is_some() || root.join("ronin.toml").exists() => {
                agent::project::inspect(root, scene.as_deref(), entity.as_deref())
            }
            None => agent::inspect(seed, entity.as_deref()),
        },
        Action::Test { scenario, seed, .. }
        | Action::Simulate {
            scenario: Some(scenario),
            seed,
            ..
        } => agent::scenario(root, &scenario, seed),
        Action::Simulate {
            ticks, seed, input, ..
        } => agent::simulate(seed.unwrap_or(SEED), ticks.unwrap_or(60), input.as_deref()),
    }
}
fn main() -> ExitCode {
    let (compact, result) = match Cli::try_parse() {
        Ok(args) => (args.json, run(&args.root, args.action)),
        Err(error) if !error.use_stderr() => {
            print!("{error}");
            return ExitCode::SUCCESS;
        }
        Err(error) => (true, Err(anyhow::anyhow!("E_USAGE: {error}"))),
    };
    let (status, body) = agent::reply(result);
    if compact {
        println!("{body}");
    } else {
        println!("{body:#}");
    }
    status.into()
}
