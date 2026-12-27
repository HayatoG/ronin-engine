use anyhow::Result;
use std::{fs, process::Command};

// Regression for an xtask binary reused between checkouts of the same code.
#[test]
fn status_is_bound_to_execution_root_and_read_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let status = || {
        Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["ronin", "status", "--json"])
            .current_dir(root)
            .output()
    };
    assert!(!status()?.status.success());
    fs::create_dir_all(root.join("xtask/src"))?;
    fs::write(root.join("xtask/src/continuity.rs"), "")?;
    fs::write(root.join("Cargo.toml"), "[workspace]")?;
    let output = status()?;
    assert!(output.status.success());
    let cursor: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(cursor["milestone"], "M00");
    assert!(!root.join(".ronin").exists());
    Ok(())
}
