use clap::{Parser, Subcommand};
use serde_json::json;

#[derive(Parser)]
#[command(version, name = "ronin-forge")]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    Capabilities,
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Action::Capabilities => json!({
            "schema_version": 1, "ok": true, "version": env!("CARGO_PKG_VERSION"),
            "compiled": ["capabilities"], "available": ["capabilities"], "requires_display": false
        }),
    };
    println!("{result}");
}
