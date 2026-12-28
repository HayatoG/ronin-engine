//! Local proof of a playable project. A preview includes source code for
//! debugging and can only be written to a new output directory.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn tree(from: &Path, to: &Path, depth: u32) -> Result<()> {
    ensure!(
        depth < 24 && fs::symlink_metadata(from)?.is_dir(),
        "E_PATH: invalid preview directory"
    );
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let e = entry?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            tree(&e.path(), &target, depth + 1)?;
        } else {
            ensure!(e.file_type()?.is_file(), "E_PATH: unsupported preview file");
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}
pub fn build(root: &Path, out: &Path, scenario: &str) -> Result<Value> {
    let inspection = crate::project::check(root)?;
    let journal = ronin_authoring::journal::Journal::open(root)?;
    let base = ronin_project::load(root)?;
    ensure!(
        journal.revision(&base.revision) == inspection["revision"],
        "E_REVISION_CONFLICT"
    );
    let spec = ronin_testkit::load(root, scenario)?;
    ensure!(
        spec.fixture == base.scene,
        "E_SCENE: preview must start at the entry point"
    );
    let run = ronin_testkit::Run::play(root, &spec)?;
    ensure!(run.report["ok"] == true, "E_ACCEPTANCE: scenario failed");
    ensure!(!out.try_exists()?, "E_CONFLICT: choose a fresh directory");
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let resolved = parent.canonicalize()?;
    let project = root.canonicalize()?;
    ensure!(
        resolved == project
            || !resolved.starts_with(&project)
            || resolved.starts_with(project.join("dist")),
        "E_PATH: use dist for local previews"
    );
    let tmp = tempfile::tempdir_in(parent)?;
    let stage = tmp.path();
    let content = stage.join("Content");
    for part in [
        "src",
        "scripts",
        "scenes",
        "prefabs",
        "input",
        "assets/runtime",
    ] {
        if root.join(part).try_exists()? {
            tree(&root.join(part), &content.join(part), 0)?;
        }
    }
    for file in ["ronin.toml", "assets/manifest.json"] {
        fs::copy(root.join(file), content.join(file))?;
    }
    ensure!(
        ronin_project::load_runtime(&content)?.revision == base.revision,
        "E_INTEGRITY: preview content"
    );
    let name = format!("ronin-player{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe()?
        .parent()
        .context("E_PATH")?
        .join(&name);
    fs::copy(&exe, stage.join(&name)).context("E_PLAYER: install ronin-player next to ronin")?;
    fs::write(
        stage.join("RONIN-LICENSES.txt"),
        ronin_templates::RONIN_LICENSES,
    )?;
    // Installed SDKs carry the player inventory. An unbundled development
    // build can create local previews before the host notices are generated.
    let bin = exe.parent().context("E_PATH")?;
    if bin.join("ronin-notices/player.txt").try_exists()? {
        let notices = ronin_project::read_local(bin, "ronin-notices/player.txt", 32 << 20)?;
        fs::write(stage.join("THIRD_PARTY_NOTICES.txt"), notices)?;
    }
    let frames = spec.frames()?;
    let report = json!({"schema_version":1,"revision":base.revision,"scenario":spec.id,
        "scene":spec.fixture,"seed":spec.seed,"frames":"inputs.json","ticks":frames.len(),
        "input_hash":spec.input_hash()?,"final":run.report["final"]["digest"]});
    fs::write(
        stage.join("inputs.json"),
        serde_json::to_vec_pretty(&frames)?,
    )?;
    fs::write(
        stage.join("request.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    fs::write(
        stage.join("Ubuntu-Font.txt"),
        include_bytes!("../../../notices/Ubuntu-Font.txt"),
    )?;
    fs::write(
        stage.join("LEIA-ME.txt"),
        format!(
            "Prévia local de desenvolvimento com fontes. Guarde em ambiente privado.\n./{name}\n./{name} --seed {} --inputs inputs.json --headless --json\n",
            spec.seed
        ),
    )?;
    ensure!(!out.try_exists()?, "E_CONFLICT: destination changed");
    fs::rename(stage, out)?;
    Ok(
        json!({"revision":inspection["revision"],"preview":out,"artifacts":[out.join(name),out.join("inputs.json"),out.join("request.json")],"record":report}),
    )
}
