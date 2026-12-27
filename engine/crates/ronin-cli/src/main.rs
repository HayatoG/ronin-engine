mod ipc;
mod mcp;
mod profile;
mod qa;
mod replay;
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
    /// Describe a tool or document (e.g. batch, input, ronin_session)
    Schema { name: String },
    /// Generate shell completions on stdout
    Completions { shell: clap_complete::Shell },
    /// Print a project-local TOML example without changing global configuration
    CodexConfig {
        #[arg(long)]
        executable: Option<PathBuf>,
    },
    /// Run the stdio MCP server for this project
    Mcp {
        #[arg(long, required = true)]
        stdio: bool,
        #[arg(long)]
        read_only: bool,
    },
    /// Send a tool call to the persistent local server. ping and shutdown manage it.
    Rpc {
        tool: String,
        #[arg(long)]
        args: Option<PathBuf>,
        #[arg(long)]
        read_only: bool,
    },
    #[command(hide = true)]
    Daemon {
        #[arg(long)]
        read_only: bool,
    },
    /// Validate a batch in a private directory and show its diff
    Plan(BatchPath),
    /// Apply a batch with an expected revision
    Apply(BatchPath),
    /// Plan two edits on a private copy and report overlapping values
    Reconcile {
        #[arg(long)]
        left: PathBuf,
        #[arg(long)]
        right: PathBuf,
        #[arg(long)]
        request_id: String,
    },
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
    /// Assemble a host release in a new or empty folder
    Build {
        #[arg(long, default_value="host", value_parser=["host"])]
        target: String,
        #[arg(long, required = true)]
        release: bool,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "1.0.0")]
        game_version: String,
    },
    /// Prepare a development build with a verified input sequence and source
    Preview {
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "complete_run")]
        scenario: String,
    },
    /// Copy a reference game to a fresh directory
    Example {
        #[command(subcommand)]
        command: Example,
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
        #[arg(long, default_value_t = 0)]
        offset: u64,
        #[arg(long, default_value_t = 20)]
        limit: u64,
        /// Describe a registered component and its editable fields
        #[arg(long, conflicts_with = "entity")]
        component: Option<String>,
        #[arg(long,default_value_t=SEED)]
        seed: u64,
    },
    /// Record scenario inputs and state digests without devices
    Record {
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        mark_at: Vec<u64>,
    },
    /// Seek, inspect, branch, compare and reduce recorded games
    Replay(replay::Play),
    /// Play a scene on the desktop
    Play(view::Play),
    /// Capture color, depth, object IDs and camera metadata offscreen
    Capture(view::Capture),
    /// Measure frustum, occlusion and passage clearance without saving images
    Observe(view::Observe),
    /// Generate a contact sheet from strictly increasing ticks
    Sheet(view::Sheet),
    /// Compare fixed-camera PNG captures, optionally masked by entity
    Diff {
        before: PathBuf,
        after: PathBuf,
        #[arg(long)]
        entity: Option<String>,
    },
    /// Create a sealed scenario job or run it in an isolated local process
    Job {
        #[command(subcommand)]
        action: Job,
    },
    /// Measure a scenario, with optional desktop or offscreen rendering
    Profile(profile::Profile),
    /// Evaluate a scenario or run the regression suite across a range of seeds
    Test(qa::Test),
    #[command(hide = true)]
    QaCase(qa::Case),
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
enum Job {
    Create {
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long, default_value_t = 30000)]
        timeout_ms: u64,
        #[arg(long)]
        out: PathBuf,
    },
    Run {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    #[command(hide = true)]
    Verify,
}
#[derive(Subcommand)]
enum Example {
    Copy {
        #[arg(value_parser=["shrine"])]
        name: String,
        #[arg(long)]
        out: PathBuf,
    },
}
#[derive(Subcommand)]
enum Forge {
    /// Read parameters, revision and operations enabled for an asset
    Inspect {
        #[arg(long)]
        asset: String,
        /// Include the complete recipe even when larger than the default response
        #[arg(long)]
        recipe: bool,
        #[arg(long, default_value_t = 0)]
        offset: u64,
        #[arg(long, default_value_t = 20)]
        limit: u64,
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
            Forge::Inspect {
                asset,
                recipe,
                offset,
                limit,
            } => {
                let mut report = author::inspect(root, &asset)?;
                if !recipe {
                    report.as_object_mut().unwrap().remove("recipe");
                }
                agent::observe::page(&mut report, "nodes", offset, limit)?;
                Ok(report)
            }
            Forge::Apply(path) => {
                author::apply(root, Mode::Apply, author::read(&path.batch)?, true)
            }
        },
        Action::Build {
            out, game_version, ..
        } => agent::build::package(root, &out, &game_version, None, || Ok(())),
        Action::Preview { out, scenario } => agent::preview::build(root, &out, &scenario),
        Action::Example {
            command: Example::Copy { out, .. },
        } => agent::project::create(&root.join(out), "courtyard"),
        Action::New { path, template } => agent::project::create(&root.join(path), &template),
        Action::Record {
            scenario,
            out,
            mark_at,
        } => agent::replay::record(root, &scenario, &out, &mark_at),
        Action::Replay(r) => r.run(root),
        Action::Play(p) => p.run(root),
        Action::Capture(c) => c.run(root),
        Action::Observe(c) => c.run(root),
        Action::Sheet(s) => s.run(root),
        Action::Diff {
            before,
            after,
            entity,
        } => {
            use ronin_render::images::{compare, read};
            Ok(
                serde_json::json!({"comparison":compare(&read(&before)?,&read(&after)?,entity.as_deref())?}),
            )
        }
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
        Action::Capabilities => Ok(agent::catalog::capabilities(false)),
        Action::Schema { name } => agent::catalog::schema(&name),
        Action::CodexConfig { executable } => {
            let path = executable
                .unwrap_or(std::env::current_exe()?)
                .canonicalize()?;
            let base = root.canonicalize()?;
            let command = serde_json::to_string(&path)?;
            let dir = serde_json::to_string(&base)?;
            Ok(
                serde_json::json!({"toml":format!("[mcp_servers.ronin]\ncommand = {command}\nargs = [\"mcp\", \"--stdio\", \"--root\", {dir}]\ncwd = {dir}\n")}),
            )
        }
        Action::Daemon { .. }
        | Action::Completions { .. }
        | Action::Mcp { .. }
        | Action::Rpc { .. } => unreachable!(),
        Action::Inspect {
            entity,
            scene,
            seed,
            component,
            offset,
            limit,
        } => match component {
            Some(name) => agent::component(&name),
            None if scene.is_some() || root.join("ronin.toml").exists() => {
                let mut v = agent::project::inspect(root, scene.as_deref(), entity.as_deref())?;
                agent::observe::page(&mut v, "entities", offset, limit)?;
                Ok(v)
            }
            None => agent::inspect(seed, entity.as_deref()),
        },
        Action::Job { action } => match action {
            Job::Create {
                scenario,
                seed,
                timeout_ms,
                out,
            } => {
                use std::io::Write;
                let job = agent::jobs::create(root, &scenario, seed, timeout_ms)?;
                if let Some(dir) = out.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let mut file =
                    std::fs::File::create_new(&out).context("E_CONFLICT: supply a new job path")?;
                file.write_all(&serde_json::to_vec_pretty(&job)?)?;
                file.sync_all()?;
                Ok(serde_json::json!({"job":job,"artifacts":[out]}))
            }
            Job::Run { job, out } => agent::jobs::run(
                root,
                &author::read(&job)?,
                &out,
                &std::sync::atomic::AtomicBool::new(false),
            ),
            Job::Verify => agent::jobs::verify(root),
        },
        Action::Profile(options) => options.run(root),
        Action::Test(test) => test.run(root),
        Action::QaCase(case) => case.run(root),
        Action::Reconcile {
            left,
            right,
            request_id,
        } => author::reconcile(
            root,
            &author::parse(author::read(&left)?, false)?,
            &author::parse(author::read(&right)?, false)?,
            &request_id,
        ),
        Action::Simulate {
            scenario: Some(scenario),
            seed,
            ..
        } => agent::scenario(root, &scenario, seed),
        Action::Simulate {
            ticks, seed, input, ..
        } => agent::simulate(seed.unwrap_or(SEED), ticks.unwrap_or(60), input.as_deref()),
    }
}
fn hub(root: &std::path::Path, read_only: bool) -> Result<agent::hub::Hub> {
    agent::hub::Hub::new(root, read_only, view::live)
}
fn server(result: Result<()>) -> ExitCode {
    if let Err(error) = result {
        eprintln!("{error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
fn output(compact: bool, (status, body): (u8, Value)) -> ExitCode {
    let mut text = if compact {
        body.to_string()
    } else {
        format!("{body:#}")
    };
    if text.len() >= 65536 && body["result"].get("recipe").is_none() {
        text = body.to_string();
        if text.len() >= 65536 {
            let (code, err) = agent::reply(Err(anyhow::anyhow!(
                "E_LIMIT: reply over 64 KiB, narrow the query with --limit and --offset or request one entity"
            )));
            println!("{err}");
            return code.into();
        }
    }
    println!("{text}");
    status.into()
}
fn main() -> ExitCode {
    let (compact, result) = match Cli::try_parse() {
        Ok(args) => match args.action {
            Action::Mcp { read_only, .. } => return server(mcp::serve(&args.root, read_only)),
            Action::Daemon { read_only } => return server(ipc::serve(&args.root, read_only)),
            Action::Completions { shell } => {
                use clap::CommandFactory;
                clap_complete::generate(
                    shell,
                    &mut Cli::command(),
                    "ronin",
                    &mut std::io::stdout(),
                );
                return ExitCode::SUCCESS;
            }
            Action::Rpc {
                tool,
                args: input,
                read_only,
            } => {
                let response = input
                    .as_deref()
                    .map(author::read)
                    .transpose()
                    .and_then(|body| {
                        ipc::client(
                            &args.root,
                            read_only,
                            &tool,
                            body.unwrap_or_else(|| serde_json::json!({})),
                        )
                    });
                return output(args.json, response.unwrap_or_else(|e| agent::reply(Err(e))));
            }
            action => (args.json, run(&args.root, action)),
        },
        Err(error) if !error.use_stderr() => {
            print!("{error}");
            return ExitCode::SUCCESS;
        }
        Err(error) => (true, Err(anyhow::anyhow!("E_USAGE: {error}"))),
    };
    if !compact
        && let Ok(data) = &result
        && data.get("bottleneck").is_some()
        && let Some(line) = data["summary"].as_str()
    {
        eprintln!("{line}");
    }
    output(compact, agent::reply(result))
}
