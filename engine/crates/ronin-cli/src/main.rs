use anyhow::Result;
use clap::{Parser, Subcommand};
use ronin_agent::{self as agent, SEED};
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
    /// Step the reference world without opening devices
    Simulate {
        #[arg(long, default_value_t = 60)]
        ticks: u64,
        #[arg(long,default_value_t=SEED)]
        seed: u64,
        #[arg(long)]
        input: Option<PathBuf>,
        #[arg(long)]
        headless: bool,
    },
}

fn run(root: &std::path::Path, action: Action) -> Result<Value> {
    match action {
        Action::New { path, template } => agent::project::create(&root.join(path), &template),
        Action::Check => agent::project::check(root),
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
        Action::Simulate {
            ticks, seed, input, ..
        } => agent::simulate(seed, ticks, input.as_deref()),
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
