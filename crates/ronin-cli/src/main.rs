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
}

fn execute(command: Action) -> Result<Value> {
    match command {
        Action::Capabilities => {
            let commands = ["capabilities"];
            Ok(json!({
                "version":env!("CARGO_PKG_VERSION"), "compiled":commands,
                "available":commands, "requires_display":false
            }))
        }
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
        Ok(cli) => match execute(cli.command) {
            Ok(mut value) => {
                value["ok"] = json!(true);
                (0, value)
            }
            Err(e) => {
                let message = format!("{e:#}");
                let code = message
                    .split([':', ' '])
                    .find(|word| word.starts_with("E_"))
                    .unwrap_or(if e.is::<std::io::Error>() {
                        "E_IO"
                    } else {
                        "E_INVALID_SOURCE"
                    });
                let status = match code {
                    "E_USAGE" | "E_CONTRACT" => 2,
                    "E_VALIDATION" | "E_PRESERVATION" => 4,
                    "E_REVISION_CONFLICT" | "E_DESTINATION_EXISTS" => 5,
                    "E_IO" | "E_CANCELLED" | "E_LIMIT" | "E_PERMISSION" => 6,
                    "E_INTERNAL" => 7,
                    _ => 3,
                };
                (status, failure(code, &message))
            }
        },
    };
    response["schema_version"] = json!(1);
    response["metrics"]["elapsed_us"] = json!(start.elapsed().as_micros());
    println!("{response}");
    ExitCode::from(status)
}
