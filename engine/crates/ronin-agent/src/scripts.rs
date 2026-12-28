//! Compile in isolation, validate a new VM against the actual entry scene,
//! then expose the executable and source identities together by atomic rename.
use anyhow::{Result, ensure};
use ronin_game::Game;
use ronin_project::{BUNDLE, Program, Project};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, sync::Arc};

fn sdk_hash(major: u32) -> Result<String> {
    Ok(blake3::hash(ronin_sdk::implementation(major)?.as_bytes())
        .to_hex()
        .to_string())
}

pub fn prepare(root: &Path, project: &Project) -> Result<Program> {
    let bundle = ronin_compiler::compile(
        root,
        &project.entry,
        ronin_sdk::implementation(project.sdk_major)?,
    )?;
    let candidate = Program::new(
        project.script_source_hash.clone(),
        sdk_hash(project.sdk_major)?,
        bundle.js,
        bundle.map,
    );
    candidate.verify()?;
    let mut next = project.clone();
    next.program = Some(Arc::new(candidate.clone()));
    let mut game = Game::from_project(root, next, &project.scene, project.seed)?;
    game.step(&Default::default())?;
    Ok(candidate)
}

pub fn refresh(root: &Path, force: bool) -> Result<Value> {
    let project = ronin_project::load(root)?;
    if project.language != "typescript" {
        return Ok(json!({"language":project.language,"compiled":false}));
    }
    if !force
        && let Some(code) = &project.program
        && code.sdk_hash == sdk_hash(project.sdk_major)?
    {
        return Ok(json!({"language":"typescript","compiled":false,"hash":code.hash}));
    }
    let candidate = prepare(root, &project)?;
    let directory = root.join("scripts");
    if let Err(e) = fs::create_dir(&directory)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    ensure!(
        fs::symlink_metadata(&directory)?.is_dir(),
        "E_PATH: invalid scripts directory"
    );
    let mut pending = tempfile::NamedTempFile::new_in(&directory)?;
    pending.write_all(&serde_json::to_vec(&candidate)?)?;
    pending.as_file().sync_all()?;
    ensure!(
        project.revision == ronin_project::load(root)?.revision,
        "E_STALE_PLAN: sources changed during compilation"
    );
    pending.persist(root.join(BUNDLE))?;
    Ok(
        json!({"language":"typescript","compiled":true,"hash":candidate.hash,"bytes":candidate.js.len(),"map_bytes":candidate.map.len()}),
    )
}
