use anyhow::{Context, Result, ensure};
use clap::Parser;
use ronin_game::Game;
use ronin_player::{Options, Session};
use ronin_project::{Project, distribution};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(name = "ronin-player", about = "Run a local game", version)]
struct Launch {
    /// Game content. Defaults to Content next to the executable.
    #[arg(long)]
    root: Option<PathBuf>,
    #[arg(long)]
    scene: Option<String>,
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long, default_value_t = 720)]
    height: u32,
    #[arg(long)]
    no_shadows: bool,
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    options: Options,
}

// Development previews can also have a Content directory. Only authoring
// languages may use that legacy path. A dangling link still counts as a
// package marker and must be rejected during verification.
fn packaged(dir: &Path) -> Result<bool> {
    for name in [
        "manifest.json",
        "checksums.blake3",
        "Content/scripts/game.js",
        "LICENCAS.txt",
    ] {
        match fs::symlink_metadata(dir.join(name)) {
            Ok(_) => return Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e).context("E_PACKAGE_INTEGRITY: package marker"),
        }
    }
    Ok(false)
}

fn open_project(exe: &Path, requested: Option<&Path>) -> Result<(PathBuf, Project, Option<Value>)> {
    let local = exe.parent().context("E_PATH: executable")?;
    let root = requested.map_or_else(|| local.join("Content"), Path::to_owned);
    // Always check the adjacent package first. --root cannot switch an
    // installed binary to arbitrary content or skip damaged controls.
    let package = if packaged(local)? {
        let player = format!("ronin-player{}", std::env::consts::EXE_SUFFIX);
        ensure!(
            exe.file_name() == Some(player.as_ref()),
            "E_PACKAGE_INTEGRITY: player name"
        );
        Some(local)
    } else if root.ends_with("Content")
        && let Some(parent) = root.parent()
        && packaged(parent)?
    {
        Some(parent)
    } else {
        None
    };
    if let Some(dir) = package {
        let (manifest, project) = distribution::open(dir)?;
        let content = dir.join("Content").canonicalize()?;
        ensure!(
            root.canonicalize().ok().as_ref() == Some(&content),
            "E_PACKAGE_INTEGRITY: --root must select installed Content"
        );
        return Ok((content, project, Some(manifest)));
    }
    let project = ronin_project::load_runtime(&root)?;
    ensure!(
        matches!(project.language.as_str(), "rust" | "typescript"),
        "E_PACKAGE_MISSING: manifest.json"
    );
    Ok((root, project, None))
}

// Resolve existing ancestors (including symlinks) without making directories
// or truncating a file. A user override must not overwrite the installation.
fn external_output(package: &Path, file: &Path) -> Result<()> {
    let absolute = std::path::absolute(file)?;
    let mut parent = PathBuf::new();
    for part in absolute
        .parent()
        .context("E_PATH: expected output filename")?
        .components()
    {
        if part == Component::ParentDir {
            parent.pop();
        } else {
            parent.push(part);
            match fs::symlink_metadata(&parent) {
                Ok(_) => parent = parent.canonicalize()?,
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    ensure!(
        !parent.starts_with(package),
        "E_PATH: saves and recordings must be outside the game package"
    );
    Ok(())
}

fn run(cli: Launch) -> Result<Value> {
    let (root, project, package) = open_project(&std::env::current_exe()?, cli.root.as_deref())?;
    if package.is_some() {
        let install = root.parent().context("E_PATH: Content")?;
        if let Some(file) = &cli.options.record {
            external_output(install, file)?;
        }
        if let Some(file) = &cli.options.save {
            external_output(install, file)?;
        } else if !cli.options.headless || cli.options.load || cli.options.save_at.is_some() {
            external_output(install, &ronin_player::user_save(&project.id)?)?;
        }
    }
    let scene = cli.scene.unwrap_or_else(|| project.scene.clone());
    let seed = cli.seed.unwrap_or(project.seed);
    let game = Game::from_project(&root, project, &scene, seed)?;
    let mut report = ronin_player::play(Session {
        root,
        game,
        inputs: Vec::new(),
        width: cli.width,
        height: cli.height,
        camera: "player".into(),
        shadows: !cli.no_shadows,
        options: cli.options,
    })?;
    if let Some(manifest) = package {
        report["package"] = json!({"verified":true,"project_id":manifest["project_id"],
            "game_version":manifest["game_version"],"engine_version":manifest["engine_version"]});
    }
    Ok(report)
}

fn main() -> ExitCode {
    let cli = Launch::parse();
    let machine = cli.json;
    match run(cli) {
        Ok(v) => {
            if machine {
                println!("{v}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if machine {
                println!("{}", json!({"ok":false,"error":format!("{e:#}")}));
            } else {
                eprintln!("{e:#}");
            }
            ExitCode::FAILURE
        }
    }
}
