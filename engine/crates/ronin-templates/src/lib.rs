//! Portable project templates. All checked-in inputs are embedded when building
//! the CLI. The generated projects use root-relative paths only.
mod assets;
mod scene;

use anyhow::{Context, Result, ensure};
use ronin_forge_bridge::source::install_project;
use serde_json::{Value, json};
use std::{fs, path::Path};

/// Terms for the Ronin components copied into a project or exported game.
/// Embed the full texts so installed, offline tools need no source checkout.
pub const RONIN_LICENSES: &str = concat!(
    "Ronin Forge / Ronin Engine · ",
    env!("CARGO_PKG_LICENSE"),
    "\n",
    "Choose either license for the original Ronin components, including the player, ",
    "template code and bundled example assets. Your own work and third-party ",
    "components retain their respective terms.\n\n",
    include_str!("../../../../LICENSE-MIT"),
    "\n",
    include_str!("../../../../LICENSE-APACHE"),
);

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
            include_str!("../../../examples/courtyard/ronin.toml").replacen(
                r#"id = "courtyard""#,
                &format!("id = {id:?}"),
                1,
            )
        } else if template == "third-person" {
            config
                .replace("src/main.rs", "src/main.ts")
                .replace(r#""rust""#, r#""typescript""#)
        } else {
            config
        };
        fs::write(dir.join("ronin.toml"), config)?;
        fs::write(dir.join("RONIN-LICENSES.txt"), RONIN_LICENSES)?;
        fs::write(
            dir.join("AGENTS.md"),
            include_str!("../templates/AGENTS.md"),
        )?;
        fs::write(dir.join(".gitignore"), "/.ronin/\n/dist/\n/target/\n")?;
        if template == "empty" {
            fs::write(
                dir.join("Cargo.toml"),
                include_str!("../templates/Cargo.toml.in"),
            )?;
            fs::write(
                dir.join("src/main.rs"),
                include_str!("../templates/empty.rs"),
            )?;
            write_json(
                dir,
                "input/actions.json",
                &json!({"schema_version":1,"actions":{}}),
            )?;
        } else {
            fs::create_dir(dir.join("scripts"))?;
            fs::write(
                dir.join("input/actions.json"),
                include_str!("../templates/actions.json"),
            )?;
            if template == "courtyard" {
                fs::write(
                    dir.join("src/main.ts"),
                    include_str!("../../../examples/courtyard/src/main.ts"),
                )?;
                fs::write(
                    dir.join("scripts/game.json"),
                    include_bytes!("../../../examples/courtyard/scripts/game.json"),
                )?;
            } else {
                // The editor sees the same public declarations as the SDK.
                // ronin check builds the bundle using its own isolated config.
                fs::write(
                    dir.join("src/main.ts"),
                    include_str!("../templates/third-person.ts"),
                )?;
                fs::write(dir.join("sdk.d.ts"), ronin_sdk::DECLARATIONS)?;
                fs::write(
                    dir.join("tsconfig.json"),
                    include_str!("../../../tools/ts/tsconfig.json").replace("sdk.ts", "sdk.d.ts"),
                )?;
                fs::write(
                    dir.join("tests/walk.json"),
                    include_str!("../templates/walk.json"),
                )?;
            }
        }
        let mut assets = Vec::new();
        if template == "courtyard" {
            fs::write(
                dir.join("game-spec.md"),
                include_str!("../../../examples/courtyard/game-spec.md"),
            )?;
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
            if template == "third-person" {
                assets = ronin_forge_bridge::props::install_environment(dir)?;
                assets.push(ronin_forge_bridge::avatar::install(dir)?);
            }
            scene::generic(dir, template == "third-person")?;
        }
        // Only the built-in template assets originate here. Imported or newly
        // authored resources retain their own license in the Forge catalog.
        for asset in &mut assets {
            asset["license"] = json!(env!("CARGO_PKG_LICENSE"));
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
