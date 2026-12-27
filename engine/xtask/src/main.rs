//! Project-local developer commands. Never linked into the player.
mod agent;
mod authoring;
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{env, path::Path};

mod animation;
mod cargo;
mod contract;
mod creation;
mod desktop;
mod documentation;
mod headless;
mod inventory;
mod journey;
mod kit;
mod live_swap;
mod package;
mod package_smoke;
mod profile;
mod regression;
mod regression_c;
mod render;
mod replay;
mod schemas;
mod scripts;
mod spatial;
mod swaps;

fn execute(command: &str) -> Result<Value> {
    match command {
        "test-docs" => documentation::verify(&package::prepare()?.0),
        "host-tools" => Ok(package::prepare()?.1),
        "sdk" => {
            let _ = package::prepare()?;
            kit::verify()
        }
        "test-build" => agent::package_proof(&package::prepare()?.0),
        "package-smoke" => package::smoke(),
        "package" => package::deliver(Path::new(
            &env::var_os("RONIN_DIST").unwrap_or_else(|| "dist".into()),
        )),
        "test-creation-desktop" => creation::desktop(),
        "test-creation" => creation::verify(),
        "test-guide" => creation::guide(),
        "test-agent" => agent::verify(),
        "test-authoring" => authoring::verify(),
        "test-script" => scripts::verify(),
        "test-desktop" => desktop::verify(),
        "test-animation" => animation::verify(),
        "verify-schemas" => schemas::run(false),
        "schemas" => schemas::run(true),
        "test-resume" => replay::check_saves(),
        "test-qa" => regression::verify(),
        "test-reconcile" => ronin_authoring::reconcile::verify(Path::new("examples/courtyard")),
        "test-replay" => replay::verify(),
        "test-jobs" => profile::jobs(),
        "test-profile" => profile::verify(),
        "test-spatial" => spatial::verify(),
        "test-render" => render::verify(),
        "test-journey" => journey::verify(),
        "test-headless" => headless::verify(),
        "verify-swap" => swaps::verify(),
        "inventory" => inventory::resolve(),
        "verify-forge" => {
            let provenance = contract::verify()?;
            let cases = ronin_forge_bridge::verify()?;
            Ok(json!({"schema_version":1,"ok":true,"provenance":provenance,"comparison":cases}))
        }
        _ => bail!("unknown engine task {command:?}, see README.md for developer commands"),
    }
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    ensure!(
        env::current_dir()?.canonicalize()? == root.canonicalize()?,
        "run cargo xtask from engine/"
    );
    let mut args = env::args().skip(1);
    let name = args.next().unwrap_or_default();
    ensure!(args.next().is_none(), "unexpected arguments");
    let result = execute(&name)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
