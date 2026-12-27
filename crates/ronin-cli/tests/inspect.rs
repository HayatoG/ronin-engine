use anyhow::Result;
use std::{fs, process::Command};
#[test]
fn bounded_inspection() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("Herói de teste.glb");
    let cases = ronin_fixtures::generate()?;
    for (file, status) in [("hero.glb", 0), ("bad-range.glb", 3)] {
        fs::write(&path, &cases[file])?;
        let out = Command::new(env!("CARGO_BIN_EXE_ronin-forge"))
            .args(["inspect", "--json"])
            .arg(&path)
            .output()?;
        let result: serde_json::Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(out.status.code(), Some(status), "{result}");
        assert_eq!(result["ok"], status == 0);
        assert!(out.stdout.len() <= 65536);
    }
    Ok(())
}
