//! Portable project templates. All checked-in inputs are embedded when building
//! the CLI. The generated projects use root-relative paths only.
mod assets;
mod scene;

use anyhow::{Context, Result, ensure};
use ronin_forge_bridge::source::install_project;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn write_json(root: &Path, name: &str, data: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(data)?;
    bytes.push(b'\n');
    fs::write(root.join(name), bytes)?;
    Ok(())
}

fn project_id(root: &Path) -> Result<String> {
    let name = root
        .file_name()
        .context("E_PATH: missing project name")?
        .to_string_lossy();
    let id = name
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    Ok(if id.bytes().any(|c| c.is_ascii_alphanumeric()) {
        id
    } else {
        "game".into()
    })
}

/// Publish to a new directory. Unknown templates and existing destinations
/// are rejected before building any asset or writing project files.
pub fn create(root: &Path, template: &str) -> Result<()> {
    ensure!(
        matches!(template, "empty" | "third-person" | "courtyard"),
        "E_TEMPLATE: {template}"
    );
    let id = project_id(root)?;
    let entry = if template == "courtyard" {
        "courtyard"
    } else {
        "main"
    };
    install_project(root, |dir| {
        for folder in [
            "assets/source",
            "assets/runtime",
            "prefabs",
            "scenes",
            "src",
            "input",
            "tests",
            ".ronin",
            "dist",
        ] {
            fs::create_dir_all(dir.join(folder))?;
        }
        let config = include_str!("../templates/ronin.toml")
            .replace("@id@", &id)
            .replace("@scene@", entry);
        let config = if template == "courtyard" {
            config
                .replace("src/main.rs", "src/main.ts")
                .replace(r#""rust""#, r#""typescript""#)
        } else {
            config
        };
        fs::write(dir.join("ronin.toml"), config)?;
        fs::write(
            dir.join("AGENTS.md"),
            include_str!("../templates/AGENTS.md"),
        )?;
        fs::write(dir.join(".gitignore"), "/.ronin/\n/dist/\n/target/\n")?;
        let (rules, actions) = if template == "empty" {
            (
                include_str!("../templates/empty.rs"),
                "{\"schema_version\":1,\"actions\":{}}\n",
            )
        } else {
            (
                include_str!("../templates/controller.rs"),
                include_str!("../templates/actions.json"),
            )
        };
        if template == "courtyard" {
            fs::create_dir_all(dir.join("scripts"))?;
            fs::write(dir.join("src/main.ts"), ronin_sdk::COURTYARD)?;
            fs::write(
                dir.join("scripts/game.json"),
                include_bytes!("../../../examples/courtyard/scripts/game.json"),
            )?;
        } else {
            fs::write(
                dir.join("Cargo.toml"),
                include_str!("../templates/Cargo.toml.in"),
            )?;
            fs::write(dir.join("src/main.rs"), rules)?;
        }
        fs::write(dir.join("input/actions.json"), actions)?;
        let mut assets = Vec::new();
        if template == "courtyard" {
            assets = assets::install(dir)?;
            scene::courtyard(dir)?;
            fs::write(
                dir.join("tests/complete_run.json"),
                include_str!("../templates/complete_run.json"),
            )?;
            fs::write(
                dir.join("tests/narrow_gate.json"),
                include_str!("../templates/narrow_gate.json"),
            )?;
            fs::write(
                dir.join("tests/locked_gate.json"),
                include_str!("../templates/locked_gate.json"),
            )?;
        } else {
            scene::generic(dir, template == "third-person")?;
        }
        write_json(
            dir,
            "assets/manifest.json",
            &json!({"schema_version":1,"assets":assets}),
        )
    })
}

#[cfg(test)]
mod tests;
