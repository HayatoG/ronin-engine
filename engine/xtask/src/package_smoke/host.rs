use super::{audit, desktop::Desktop};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

struct Case {
    host: Desktop,
    project_id: String,
    scene: String,
    assets: BTreeSet<String>,
    player_hash: String,
}

impl Case {
    fn build(&self, cli: &Path, out: &Path, version: &str) -> Result<Value> {
        let run = Command::new(cli)
            .current_dir(&self.host.project)
            .arg("--root")
            .arg(&self.host.project)
            .args(["build", "--target", "host", "--release", "--out"])
            .arg(out)
            .args(["--game-version", version, "--json"])
            .output()?;
        ensure!(
            run.status.success(),
            "E_BUILD: {} {version}: {} {}",
            self.project_id,
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let report: Value = serde_json::from_slice(&run.stdout)?;
        ensure!(
            report["ok"] == true
                && report["result"]["game_version"] == version
                && report["result"]["project_id"] == self.project_id,
            "E_BUILD: wrong project or version {report}"
        );
        Ok(report["result"].clone())
    }

    fn inspect(&self, build: &Value) -> Result<Value> {
        let inventory = audit::inspect(
            &self.host.install,
            build["game_version"]
                .as_str()
                .context("E_BUILD: missing game version")?,
            &self.scene,
            &self.assets,
            &self.player_hash,
        )?;
        ensure!(
            inventory["manifest_blake3"] == build["manifest_blake3"]
                && inventory["assets"] == build["assets"]
                && inventory["project_id"] == self.project_id
                && inventory["scene"] == build["scene"]
                && inventory["inventory"]["Content/scripts/game.js"] == build["script_blake3"],
            "E_PACKAGE_INTEGRITY: CLI and actual package disagree"
        );
        Ok(inventory)
    }

    fn negatives(&self) -> Result<Value> {
        let asset = self
            .assets
            .first()
            .context("E_PACKAGE: no runtime assets")?;
        let relative = format!("Content/assets/runtime/{asset}/model.glb");
        let model = self.host.install.join(&relative);
        let held = self.host.project.join("withheld.glb");
        fs::rename(&model, &held)?;
        let missing = self.host.reject("E_PACKAGE_MISSING");
        fs::rename(held, &model)?;
        missing?;
        let manifest = self.host.install.join("manifest.json");
        let bytes = fs::read(&manifest)?;
        let mut changed: Value = serde_json::from_slice(&bytes)?;
        changed["game_version"] = json!("9.9.9");
        fs::write(&manifest, serde_json::to_vec_pretty(&changed)?)?;
        let corrupt = self.host.reject("E_PACKAGE_INTEGRITY");
        fs::write(manifest, bytes)?;
        corrupt?;
        Ok(
            json!({"withheld":relative,"missing":"E_PACKAGE_MISSING","tampered":"E_PACKAGE_INTEGRITY"}),
        )
    }
}

fn exercise(tools: &Path, player_hash: &str, id: &str) -> Result<Value> {
    let folder = tempfile::Builder::new()
        .prefix("ronin-r19-")
        .tempdir_in("/private/tmp")?;
    let root = folder.path().canonicalize()?;
    let host = Desktop::new(&root, tools, id)?;
    crate::desktop::copy_dir(&Path::new("examples").join(id), &host.project)?;
    fs::create_dir_all(host.project.join(".ronin/cache"))?;
    for private in [
        ".env",
        ".ronin/cache/private.txt",
        "assets/source/unused-private.txt",
    ] {
        fs::write(host.project.join(private), audit::CANARY)?;
    }
    let scenario = ronin_testkit::load(&host.project, "complete_run")?;
    let frames = scenario.frames()?;
    fs::write(&host.inputs, serde_json::to_vec(&frames)?)?;
    let case = Case {
        project_id: id.into(),
        scene: scenario.fixture.clone(),
        assets: audit::assets(&host.project, &scenario.fixture)?,
        player_hash: player_hash.into(),
        host,
    };
    let desktop = &case.host;
    let cli = tools.join("ronin");
    let old = root.join("first");
    let first = case.build(&cli, &old, "1.0.0")?;
    fs::rename(old, &desktop.install)?;
    let initial = case.inspect(&first)?;
    let policy = desktop.policy()?;
    let save = desktop.save(id);
    ensure!(!save.try_exists()?, "E_SAVE: dirty profile");
    let full = desktop.play(false, scenario.max_ticks, &first)?;
    let save_hash = audit::hash(&save)?;
    let slot: Value = serde_json::from_slice(&fs::read(&save)?)?;
    ensure!(
        slot["blake3"] == full["save"]["blake3"]
            && slot["data"]["project"] == id
            && slot["data"]["simulation"]["tick"] == 130
            && slot["data"]["progress"]["flags"]["victory"] == false
            && slot["data"]["project_revision"] == first["runtime_revision"],
        "E_SAVE: wrong game, tick or content"
    );
    ensure!(
        initial == case.inspect(&first)?,
        "E_PACKAGE: wrote into install folder"
    );
    let next = root.join("update");
    let update = case.build(&cli, &next, "1.0.1")?;
    ensure!(
        first["runtime_revision"] == update["runtime_revision"]
            && first["manifest_blake3"] != update["manifest_blake3"],
        "E_UPDATE: expected version-only change"
    );
    // Retire the entire old game under the inaccessible authoring directory.
    // No reads from the previous install can make this update succeed.
    fs::rename(&desktop.install, desktop.project.join("retired-1.0.0"))?;
    fs::rename(next, &desktop.install)?;
    let updated = case.inspect(&update)?;
    for (path, hash) in initial["inventory"]
        .as_object()
        .context("E_PACKAGE: inventory")?
    {
        if path.starts_with("Content/") {
            ensure!(
                updated["inventory"][path] == *hash,
                "E_UPDATE: changed gameplay file {path}"
            );
        }
    }
    let resumed = desktop.play(true, scenario.max_ticks, &update)?;
    ensure!(
        full["game"] == resumed["game"] && audit::hash(&save)? == save_hash,
        "E_RESUME: update changed save or final game state"
    );
    let negatives = case.negatives()?;
    ensure!(
        updated == case.inspect(&update)? && audit::hash(&save)? == save_hash,
        "E_PACKAGE: integrity probes affected installation or save"
    );
    Ok(
        json!({"project":id,"inputs":frames.len(),"input_hash":scenario.input_hash()?,
        "seed":scenario.seed,"isolated":policy,"folder":desktop.install.file_name().and_then(|p|p.to_str()),
        "initial":initial,"updated":updated,"play":full,"resumed":resumed,
        "default_user_save":true,"save_blake3":save_hash,"negatives":negatives}),
    )
}

/// `bin` is the release target directory selected by the outer packaging task.
pub fn verify(bin: &Path) -> Result<Value> {
    let bin = bin.canonicalize()?;
    let tree = audit::dependencies()?;
    let hash = audit::hash(&bin.join("ronin-player"))?;
    let mut games = Vec::new();
    for project in ["courtyard", "lanterns"] {
        games.push(exercise(&bin, &hash, project).with_context(|| format!("R19: {project}"))?);
    }
    Ok(
        json!({"ok":true,"schema_version":1,"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "player_blake3":hash,"normal_dependencies":tree,"games":games,"distribution":"local"}),
    )
}
