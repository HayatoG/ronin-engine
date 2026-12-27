use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{process::Command, time::Instant};

pub fn verify() -> Result<Value> {
    let out = Command::new("cargo")
        .args([
            "tree",
            "--locked",
            "--offline",
            "--no-default-features",
            "-p",
            "ronin-sim",
            "-e",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()?;
    ensure!(
        out.status.success(),
        "E_TREE: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let names = String::from_utf8(out.stdout)?;
    for name in names.lines().filter_map(|l| l.split_whitespace().next()) {
        ensure!(
            !matches!(
                name,
                "winit"
                    | "wgpu"
                    | "ronin-render"
                    | "ronin-platform"
                    | "ronin-audio"
                    | "kira"
                    | "cpal"
                    | "ronin-forge"
                    | "ronin-forge-bridge"
                    | "ronin-cli"
                    | "rmcp"
                    | "bevy"
                    | "tokio"
            ),
            "E_PROFILE: {name} in CPU graph"
        );
    }
    crate::cargo::integration("ronin-cli", "process")?;
    crate::cargo::integration("xtask", "world")?;
    let start = Instant::now();
    let runs = ronin_sim::verify_determinism()?;
    Ok(
        json!({"ok":true,"schema_version":1,"profile":"sim","verification_us":start.elapsed().as_micros(),"determinism":runs,"journey":crate::journey::verify()?}),
    )
}
