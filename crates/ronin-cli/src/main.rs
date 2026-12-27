use anyhow::Result;
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::process::ExitCode;
use std::time::Instant;

#[derive(Parser)]
#[command(
    version,
    name = "ronin-forge",
    about = "Offline asset authoring and verification"
)]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Report supported operations on this host.
    Capabilities,
    /// Prepare an atomic GLB, game manifest and coverage report.
    Bake {
        input: std::path::PathBuf,
        #[arg(long, default_value = "game-static")]
        profile: String,
        #[arg(long)]
        settings: Option<std::path::PathBuf>,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Export a rigid, static scene as OBJ with explicit losses.
    ExportObj {
        input: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    EditRegion {
        input: std::path::PathBuf,
        #[arg(long)]
        edit: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    Create {
        input: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    Mcp {
        #[arg(long, required = true)]
        stdio: bool,
        #[arg(long)]
        root: std::path::PathBuf,
    },
    Preview {
        input: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
        #[arg(long, default_value = "cpu")]
        backend: String,
        #[arg(long, value_delimiter = ',', default_value = "front,side,top,iso")]
        views: Vec<String>,
        #[arg(long, default_value_t = 512)]
        size: u32,
        #[arg(long, default_value_t = 0.)]
        time: f32,
        #[arg(long)]
        selection: Option<u32>,
    },
    Select {
        input: std::path::PathBuf,
        #[arg(long)]
        part: String,
        #[arg(long)]
        selection: std::path::PathBuf,
    },
    Build {
        input: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    Verify {
        before: std::path::PathBuf,
        after: std::path::PathBuf,
        #[arg(long)]
        batch: std::path::PathBuf,
    },
    Plan {
        project: std::path::PathBuf,
        #[arg(long)]
        batch: std::path::PathBuf,
    },
    Apply {
        project: std::path::PathBuf,
        #[arg(long)]
        batch: std::path::PathBuf,
    },
    Undo {
        project: std::path::PathBuf,
        #[arg(long)]
        expected_revision: String,
    },
    Redo {
        project: std::path::PathBuf,
        #[arg(long)]
        expected_revision: String,
    },
    Import {
        input: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    Export {
        project: std::path::PathBuf,
        #[arg(long)]
        policy: String,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// List rigid targets, references and rest bounds.
    Inspect {
        input: std::path::PathBuf,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        parent: Option<String>,
        #[arg(long)]
        eligible_only: bool,
    },
}

fn execute(command: Action) -> Result<Value> {
    match command {
        Action::Import { input, out } => ronin_forge::import(&input, &out),
        Action::Export {
            project,
            policy,
            out,
        } => ronin_forge::export(&project, &policy, &out),
        Action::Plan { project, batch } => {
            ronin_forge::agent_edit(&project, ronin_forge::json_input(&batch)?, false)
        }
        Action::Apply { project, batch } => {
            ronin_forge::agent_edit(&project, ronin_forge::json_input(&batch)?, true)
        }
        Action::Undo {
            project,
            expected_revision,
        } => ronin_forge::history(&project, &expected_revision, false),
        Action::Redo {
            project,
            expected_revision,
        } => ronin_forge::history(&project, &expected_revision, true),
        Action::Verify {
            before,
            after,
            batch,
        } => ronin_forge::verify(&before, &after, &ronin_forge::read_batch(&batch)?),
        Action::Build { input, out } => ronin_forge::model::build(&input, &out),
        Action::Select {
            input,
            part,
            selection,
        } => {
            let source = ronin_forge::model::recipe(&input)?;
            let query = serde_json::from_slice(&ronin_forge::read_limited(&selection)?)?;
            ronin_forge::model::select(&source, &part, &query)
        }
        Action::Preview {
            input,
            out,
            backend,
            views,
            size,
            time,
            selection,
        } => ronin_forge::preview::preview(&input, &out, &views, &backend, size, time, selection),
        Action::Mcp { .. } => anyhow::bail!("E_INTERNAL: protocol handler"),
        Action::Create { input, out } => {
            ronin_forge::create_recipe(ronin_forge::json_input(&input)?, &out)
        }
        Action::Bake {
            input,
            profile,
            settings,
            out,
        } => {
            let options = if let Some(path) = settings {
                serde_json::from_value(ronin_forge::json_input(&path)?)?
            } else {
                ronin_forge::bake::BakeProfile::named(&profile)?
            };
            ronin_forge::bake::publish(&input, &options, &out)
        }
        Action::ExportObj { input, out } => ronin_forge::bake::obj(&input, &out),
        Action::EditRegion { input, edit, out } => {
            ronin_forge::edit_region(&input, ronin_forge::json_input(&edit)?, &out)
        }
        Action::Capabilities => {
            let mut info = ronin_forge::capabilities();
            for key in ["compiled", "available"] {
                info[key].as_array_mut().unwrap().push(json!("mcp.stdio"));
            }
            Ok(info)
        }
        Action::Inspect {
            input,
            offset,
            limit,
            parent,
            eligible_only,
        } => ronin_forge::inspect_page(
            ronin_forge::inspect(&input)?,
            &ronin_forge::InspectQuery {
                offset,
                limit,
                parent,
                eligible_only,
            },
        ),
    }
}

fn failure(code: &str, message: &str) -> Value {
    json!({"ok":false,"code":code,"changed":[],"artifacts":[],
        "diagnostics":[{"code":code,"message":message}]})
}

fn main() -> ExitCode {
    let start = Instant::now();
    let (status, mut response) = match Cli::try_parse() {
        Err(e) if e.use_stderr() && std::env::args_os().any(|a| a == "--json") => {
            (2, failure("E_USAGE", &e.to_string()))
        }
        Err(e) => e.exit(),
        Ok(Cli {
            command: Action::Mcp { root, .. },
            ..
        }) => {
            return match ronin_mcp::serve(&root) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e:#}");
                    ExitCode::from(6)
                }
            };
        }
        Ok(cli) => match execute(cli.command) {
            Ok(mut value) => {
                value["ok"] = json!(true);
                (0, value)
            }
            Err(e) => {
                let message = format!("{e:#}");
                let code = ronin_forge::error_code(&e);
                let status = match code.as_str() {
                    "E_USAGE" | "E_CONTRACT" => 2,
                    "E_VALIDATION" | "E_PRESERVATION" => 4,
                    "E_REVISION_CONFLICT" | "E_DESTINATION_EXISTS" => 5,
                    "E_IO" | "E_CANCELLED" | "E_LIMIT" | "E_PERMISSION" => 6,
                    "E_INTERNAL" => 7,
                    _ => 3,
                };
                (status, failure(&code, &message))
            }
        },
    };
    response["schema_version"] = json!(1);
    response["metrics"]["elapsed_us"] = json!(start.elapsed().as_micros());
    let response = match ronin_forge::envelope(response) {
        Ok(v) => v,
        Err(e) => {
            println!("{}", failure("E_INTERNAL", &e.to_string()));
            return ExitCode::from(7);
        }
    };
    let encoded = response.to_string();
    if encoded.len() > 65536 {
        let short = failure(
            "E_LIMIT",
            "Response exceeds 64 KiB. Narrow the selection or use pagination.",
        );
        println!("{short}");
        return ExitCode::from(6);
    }
    println!("{encoded}");
    ExitCode::from(status)
}
