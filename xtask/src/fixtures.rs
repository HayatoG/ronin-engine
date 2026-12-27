use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn create(dir: &Path) -> Result<Vec<PathBuf>> {
    let inputs = ronin_fixtures::generate()?;
    let manifest: Value = serde_json::from_slice(&fs::read("fixtures/manifest.json")?)?;
    ensure!(
        manifest["files"]
            .as_object()
            .is_some_and(|f| f.len() == inputs.len()),
        "fixture inventory mismatch"
    );
    fs::create_dir_all(dir)?;
    let mut files = Vec::new();
    for (name, bytes) in inputs {
        let hash = blake3::hash(&bytes).to_hex().to_string();
        ensure!(
            manifest["files"][&name]["blake3"] == hash,
            "fixture changed: {name} {hash}"
        );
        let target = dir.join(name);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::Write::write_all(&mut tmp, &bytes)?;
        tmp.persist_noclobber(&target)?;
        files.push(target);
    }
    Ok(files)
}

pub fn fixtures(out: &Path) -> Result<()> {
    let dir = xtask::output_dir(out)?;
    let files = create(&dir)?;
    println!("{}", json!({"ok":true,"directory":dir,"files":files}));
    Ok(())
}

pub fn verify(extra: &[String]) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut files: Vec<String> = create(dir.path())?
        .iter()
        .map(|file| {
            let sign = if file.ends_with("bad-range.glb") {
                "!"
            } else {
                ""
            };
            format!("{sign}{}", file.display())
        })
        .collect();
    for (group, name) in [("chest", "chest"), ("door", "door"), ("door", "narrow")] {
        let target = dir.path().join(format!("{name}.glb"));
        ronin_forge::model::build(
            Path::new(&format!("examples/{group}/{name}.forge.json")),
            &target,
        )?;
        files.push(target.to_string_lossy().into_owned());
    }
    files.extend(
        crate::game::verify(dir.path())?
            .iter()
            .map(|p| p.to_string_lossy().into_owned()),
    );
    files.extend_from_slice(extra);
    let status = Command::new("node")
        .arg("tools/validator/validate.cjs")
        .args(files)
        .status()?;
    ensure!(status.success(), "Khronos validation failed");
    Ok(())
}
