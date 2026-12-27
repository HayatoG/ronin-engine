//! Produce a local candidate. No downloaded installers, code signing,
//! external publishing services or mutation of a previous distribution.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn run(command: &mut Command) -> Result<Vec<u8>> {
    let result = command.output()?;
    ensure!(
        result.status.success(),
        "E_DISTRIBUTION: {}\n{}",
        String::from_utf8_lossy(&result.stderr),
        String::from_utf8_lossy(&result.stdout)
    );
    Ok(result.stdout)
}

fn hash(path: &Path) -> Result<String> {
    let mut state = blake3::Hasher::new();
    std::io::copy(&mut fs::File::open(path)?, &mut state)?;
    Ok(state.finalize().to_hex().to_string())
}

pub fn prepare() -> Result<(PathBuf, Value)> {
    let workspace = env::current_dir()?.canonicalize()?;
    let repo = workspace
        .parent()
        .context("E_PATH")?
        .to_str()
        .context("E_PATH")?;
    let home = env::var("HOME").context("E_PATH: HOME required on the distribution host")?;
    let flags = format!(
        "--remap-path-prefix={repo}=ronin\u{1f}--remap-path-prefix={home}=user\u{1f}-Cstrip=symbols"
    );
    run(Command::new(env!("CARGO"))
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .env("RONIN_DISTRIBUTION", "1")
        .args([
            "build",
            "--release",
            "-j",
            "5",
            "--offline",
            "--locked",
            "-p",
            "ronin-cli",
            "-p",
            "ronin-player",
            "--features",
            "ronin-player/desktop,ronin-player/script",
        ]))?;
    let dir = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "target".into())
        .join("release")
        .canonicalize()?;
    let texts: Value = serde_json::from_slice(&run(Command::new("python3")
        .args(["-B", "tools/notices.py"])
        .arg(dir.join("ronin-notices")))?)?;
    for name in ["player", "sdk"] {
        ensure!(
            texts[name]["missing_text"] == json!([])
                && texts[name]["count"].as_u64().is_some_and(|n| n > 0),
            "E_LICENSE: {name}"
        );
    }
    let mut report = json!({"notices":texts,"os":env::consts::OS,"arch":env::consts::ARCH,"version":env!("CARGO_PKG_VERSION")});
    for file in ["ronin", "ronin-player"] {
        let name = format!("{file}{}", env::consts::EXE_SUFFIX);
        let bytes = fs::read(dir.join(name))?;
        for private in [repo, home.as_str()] {
            if private.len() >= 4 {
                ensure!(
                    !bytes
                        .windows(private.len())
                        .any(|v| v == private.as_bytes()),
                    "E_PATH: host path embedded in {file}"
                );
            }
        }
        report[file] =
            json!({"bytes":bytes.len(),"blake3":blake3::hash(&bytes).to_hex().to_string()});
    }
    Ok((dir, report))
}

pub fn smoke() -> Result<Value> {
    let (bin, inventory) = prepare()?;
    let package = crate::package_smoke::verify(&bin)?;
    let protocol = crate::agent::package_proof(&bin)?;
    let sdk = crate::kit::verify()?;
    Ok(json!({"ok":true,"inventory":inventory,"package":package,"protocol":protocol,"sdk":sdk}))
}

fn game(bin: &Path, id: &str, dest: &Path) -> Result<Value> {
    let mut cli = Command::new(bin.join("ronin"));
    cli.args([
        "--root",
        &format!("examples/{id}"),
        "build",
        "--target",
        "host",
        "--release",
        "--out",
    ])
    .arg(dest)
    .arg("--json");
    let reply: Value = serde_json::from_slice(&run(&mut cli)?)?;
    ensure!(
        reply["ok"] == true && reply["result"]["project_id"] == id,
        "E_DISTRIBUTION: {id}"
    );
    let mut report = reply["result"].clone();
    report.as_object_mut().unwrap().remove("artifacts");
    Ok(report)
}

fn archive(stage: &Path, name: &str) -> Result<Value> {
    let file = format!(
        "{name}-{}-{}-{}.tar.gz",
        env!("CARGO_PKG_VERSION"),
        env::consts::OS,
        env::consts::ARCH
    );
    run(Command::new("tar")
        .current_dir(stage)
        .env("COPYFILE_DISABLE", "1")
        .args(["-czf", &file, name]))?;
    let tmp = tempfile::Builder::new()
        .prefix("Ronin pacote あ ")
        .tempdir()?;
    run(Command::new("tar")
        .current_dir(stage)
        .env("COPYFILE_DISABLE", "1")
        .args(["-xzf", &file, "-C"])
        .arg(tmp.path()))?;
    let dir = tmp.path().join(name);
    if name == "RoninSDK" {
        crate::kit::audit(&dir)?;
    } else {
        ronin_project::distribution::verify(&dir)?;
    }
    let digest = hash(&stage.join(&file))?;
    fs::write(
        stage.join(format!("{file}.blake3")),
        format!("{digest}  {file}\n"),
    )?;
    Ok(
        json!({"file":file,"bytes":fs::metadata(stage.join(&file))?.len(),"blake3":digest,"verified_after_extraction":true}),
    )
}

pub fn deliver(dest: &Path) -> Result<Value> {
    let (bin, info) = prepare()?;
    let mut report = json!({"schema_version":1,"inventory":info,"local":true,"published":false,"games":{},"archives":{}});
    fs::create_dir_all(dest)?;
    ensure!(
        fs::symlink_metadata(dest)?.is_dir(),
        "E_PATH: distribution root"
    );
    let parent = dest;
    let stage = tempfile::Builder::new()
        .prefix(".ronin-distribution-")
        .tempdir_in(parent)?;
    for (id, name) in [("courtyard", "Santuario"), ("lanterns", "Lanternas")] {
        report["games"][name] = game(&bin, id, &stage.path().join(name))?;
    }
    report["sdk"] = crate::kit::stage(&stage.path().join("RoninSDK"), &bin)?;
    for name in ["Santuario", "Lanternas", "RoninSDK"] {
        report["archives"][name] = archive(stage.path(), name)?;
    }
    report["ok"] = json!(true);
    fs::write(
        stage.path().join("release.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    let mut entries = fs::read_dir(stage.path())?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name() == "release.json");
    for e in &entries {
        let path = dest.join(e.file_name());
        ensure!(
            !path.try_exists()? && !path.is_symlink(),
            "E_CONFLICT: release already exists, choose a fresh RONIN_DIST folder"
        );
    }
    for e in entries {
        fs::rename(e.path(), dest.join(e.file_name()))?;
    }
    Ok(report)
}
