use super::*;
use std::time::Instant;

fn argv(command: &str) -> Vec<String> {
    command
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect()
}

pub(super) fn base() -> Vec<Vec<String>> {
    [
        "fmt --all -- --check",
        "check --workspace --locked",
        "clippy --workspace --all-targets --locked -- -D warnings",
        "test --workspace --locked",
        "test --workspace --no-default-features --locked",
    ]
    .map(argv)
    .into()
}

pub(super) fn transfer() -> Vec<Vec<String>> {
    let mut checks = base();
    checks.extend([
        "build --locked --workspace",
        "xtask fixtures", "xtask check-schemas", "xtask demo helmet", "xtask demo chest",
        "xtask verify-assets", "xtask verify-consumer", "xtask package-smoke",
        "test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime",
        "test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features authoring",
        "tree --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime -e normal",
    ].map(argv));
    checks
}

pub(super) fn engine_release() -> Vec<Vec<String>> {
    [
        "test --locked -p ronin-sim --no-default-features",
        "xtask verify-forge",
        "xtask verify-schemas",
        "xtask test-headless",
        "xtask test-agent",
        "xtask test-replay",
        "xtask test-render",
        "xtask package-smoke",
        "tree --locked -p ronin-player -e normal --no-default-features --features desktop,script",
    ]
    .map(argv)
    .into()
}

fn walk(root: &Path, dir: &Path, hasher: &mut blake3::Hasher, engine: bool) -> Result<()> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort_unstable();
    for path in paths {
        let rel = path
            .strip_prefix(root)?
            .to_str()
            .context("non-Unicode input path")?
            .replace('\\', "/");
        if matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some("target" | "node_modules" | "dist" | ".git" | ".DS_Store" | ".ronin" | ".cairina")
        ) || matches!(
            rel.as_str(),
            "out"
                | "fixtures/generated"
                | "docs/progress.md"
                | "engine/docs/progress.md"
                | "integrations/unity/Library"
                | "integrations/unity/Temp"
                | "integrations/unity/Logs"
                | "integrations/unity/Obj"
                | "integrations/unity/UserSettings"
                | "integrations/unity/ProjectSettings/PackageManager.policy"
        ) || (rel == "engine" && !engine)
        {
            continue;
        }
        let kind = path.symlink_metadata()?.file_type();
        ensure!(!kind.is_symlink(), "symlink in verification inputs {rel}");
        if kind.is_dir() {
            walk(root, &path, hasher, engine)?;
        } else if kind.is_file() {
            let mut file = File::open(&path)?;
            hasher
                .update(&(rel.len() as u64).to_le_bytes())
                .update(rel.as_bytes());
            hasher
                .update(&file.metadata()?.len().to_le_bytes())
                .update_reader(&mut file)?;
        }
    }
    Ok(())
}

pub(super) fn inputs(root: &Path, engine: bool) -> Result<String> {
    let mut h = blake3::Hasher::new();
    walk(root, root, &mut h, engine)?;
    Ok(h.finalize().to_hex().to_string())
}

fn clean(root: &Path, bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(bytes).replace(root.to_string_lossy().as_ref(), ".");
    if let Some(home) = std::env::home_dir() {
        text = text.replace(home.to_string_lossy().as_ref(), "~");
    }
    text.replace(std::env::temp_dir().to_string_lossy().as_ref(), "<tmp>/")
}

fn excerpt(text: &str) -> String {
    const LIMIT: usize = 64 * 1024;
    if text.len() <= LIMIT {
        return text.to_owned();
    }
    format!(
        "{}\n[... output truncated, BLAKE3 {} ...]\n{}",
        &text[..text.floor_char_boundary(LIMIT / 2)],
        digest(text.as_bytes()),
        &text[text.ceil_char_boundary(text.len() - LIMIT / 2)..]
    )
}

fn validate_runtime(output: &str, player: bool) -> Result<()> {
    for name in [
        "ronin-cli",
        "ronin-forge",
        "ronin-mcp",
        "ronin-document",
        "ronin-geometry",
        "ronin-preview",
        "ronin-bake",
        "ronin-render",
        "ronin-sim",
        "rmcp",
        "wgpu",
    ] {
        if player && matches!(name, "ronin-render" | "ronin-sim" | "wgpu") {
            continue;
        }
        ensure!(
            !output.split_whitespace().any(|word| word == name),
            "unexpected runtime dependency {name}"
        );
    }
    ensure!(
        output.split_whitespace().any(|word| word == "ronin-asset"),
        "missing asset contract"
    );
    Ok(())
}

fn run_cargo(
    root: &Path,
    dir: &Path,
    log: &mut File,
    commands: &[Vec<String>],
    fresh: bool,
) -> Result<()> {
    let tmp = fresh.then(tempfile::tempdir).transpose()?;
    for args in commands {
        let cmd = format!("cargo {}", args.join(" "));
        writeln!(log, "$ {cmd}")?;
        let mut cargo = Command::new("cargo");
        if fresh {
            cargo.env("CARGO_NET_OFFLINE", "true");
        }
        cargo
            .current_dir(dir)
            .args(args)
            .env("CARGO_TERM_COLOR", "never");
        if let Some(build) = &tmp {
            cargo.env("CARGO_TARGET_DIR", build.path());
        }
        let start = Instant::now();
        let result = cargo.output().with_context(|| cmd.clone())?;
        let stdout = clean(root, &result.stdout);
        writeln!(
            log,
            "{}\n{}\n{} {:?}\n",
            excerpt(&stdout),
            excerpt(&clean(root, &result.stderr)),
            result.status,
            start.elapsed()
        )?;
        log.sync_all()?;
        ensure!(result.status.success(), "{cmd} failed");
        if args[0] == "tree" {
            validate_runtime(&stdout, !fresh)?;
        } else if args[0] == "test" {
            ensure!(
                stdout.lines().any(|s| s.starts_with("test result: ok.")
                    && !s.starts_with("test result: ok. 0 passed")),
                "no active tests in {cmd}"
            );
        }
    }
    Ok(())
}

pub(super) fn execute(
    root: &Path,
    milestone: &str,
    commands: &[Vec<String>],
    checkpoints: &[Proof],
    blocked: &[String],
) -> Result<Proof> {
    let engine = milestone.starts_with('E');
    let handoff = milestone == "F1-F6";
    let dir = if engine {
        root.join("engine")
    } else {
        root.to_owned()
    };
    let hash = inputs(root, engine)?;
    let base = root.join(".ronin/evidence").join(milestone);
    fs::create_dir_all(&base)?;
    let folder = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(&base)?
        .keep();
    let log_path = folder.join("commands.log");
    let mut log = File::create_new(&log_path)?;
    let run = run_cargo(root, &dir, &mut log, commands, handoff).and_then(|()| {
        if handoff {
            for file in [
                "docs/engine-handoff.md",
                "docs/release.md",
                "THIRD_PARTY_NOTICES.txt",
                "LICENSE-STATUS.md",
                "README.md",
                "CHANGELOG.md",
                "SECURITY.md",
                "CONTRIBUTING.md",
                "docs/guia.md",
                "examples/game/checksums.json",
                "schemas/manifest.v1.json",
                "crates/ronin-asset/src/lib.rs",
                "crates/ronin-forge/src/lib.rs",
                "fixtures/manifest.json",
                "integrations/consumer-rust/Cargo.lock",
            ] {
                ensure!(
                    root.join(file).metadata().with_context(|| file)?.len() > 0,
                    "empty {file}"
                );
            }
        }
        ensure!(
            hash == inputs(root, engine)?,
            "verification inputs changed during checks"
        );
        Ok(())
    });
    let source = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|r| r.status.success())
        .map(|r| String::from_utf8_lossy(&r.stdout).trim().to_owned());
    let command = commands
        .iter()
        .map(|c| format!("cargo {}", c.join(" ")))
        .collect::<Vec<_>>()
        .join(" && ");
    let mut summary = json!({
        "schema_version":1, "milestone":milestone, "ok":run.is_ok(), "error":run.as_ref().err().map(ToString::to_string),
        "input_hash":hash, "source":source, "lockfile_hash":digest(&fs::read(dir.join("Cargo.lock"))?),
        "command":command, "commands":commands, "blocked_checks":blocked,
        "log":log_path.strip_prefix(root)?, "log_hash":digest(&fs::read(&log_path)?),
        "os":std::env::consts::OS, "arch":std::env::consts::ARCH,
    });
    if handoff {
        summary["checkpoints"] = json!(checkpoints);
        if run.is_ok() {
            let release: Value = read(&root.join(".ronin/evidence/M13/package.json"))?;
            ensure!(
                release["ok"] == true
                    && release["version"] == env!("CARGO_PKG_VERSION")
                    && release["blake3"].as_str().is_some_and(|h| h.len() == 64)
                    && release["smoke"].is_object(),
                "missing promotion proof"
            );
            let consumer_lock = digest(&fs::read(
                root.join("integrations/consumer-rust/Cargo.lock"),
            )?);
            let entries = |p: &str| -> Result<Value> {
                Ok(json!({"file":p,"blake3":digest(&fs::read(root.join(p))?)}))
            };
            summary["checks"] = json!({
                "F1":{"milestones":checkpoints.len(),"clean_build":true,"archive":release["archive"],"blake3":release["blake3"],"package_version":release["version"],"promotion":".ronin/evidence/M13/package.json"},
                "F2":{"schema":entries("schemas/manifest.v1.json")?,"asset_version":ronin_asset::VERSION,"native":"crates/ronin-asset","facade":"crates/ronin-forge/src/bake.rs","reader":"crates/ronin-asset-io","coordinates":"right handed, Y up, metres, TRS, xyzw"},
                "F3":{"workspace":"integrations/consumer-rust","lock_blake3":consumer_lock,"check":"cargo xtask verify-consumer","comparison":".ronin/evidence/M13/consumer/parity.json"},
                "F4":{"corpus":entries("examples/game/checksums.json")?,"fixtures":entries("fixtures/manifest.json")?,"profiles":["game-static","game-character"]},
                "F5":{"checks":["bad_updates_do_not_mutate_snapshot_instances_or_last_change","t16_mismatched_manifest_and_out_of_range_table_are_atomic","invalid_track_does_not_replace_open_clip","references_resolve_and_corruption_is_fatal"]},
                "F6":{"handoff":entries("docs/engine-handoff.md")?,"matrix":entries("docs/format-matrix.md")?,"release":entries("docs/release.md")?}
            });
        }
        if run.is_ok() {
            summary["unity"] = if blocked.iter().any(|x| x.contains("Unity")) {
                json!({"verified":false,"reason":blocked})
            } else {
                crate::unity::verified_record()?
            };
        }
        summary["contract"] = json!({"details":"docs/engine-handoff.md","profiles":["runtime","authoring"],
            "position_m":1e-5, "angle_rad":1e-4, "incompatibilities":"docs/engine-handoff.md"});
    }
    let path = folder.join("summary.json");
    let bytes = serde_json::to_vec_pretty(&summary)?;
    atomic(&path, &bytes, false)?;
    run.with_context(|| format!("see {}", log_path.display()))?;
    Ok(Proof {
        milestone: milestone.into(),
        input_hash: hash,
        command,
        evidence: path.strip_prefix(root)?.to_string_lossy().into_owned(),
        digest: digest(&bytes),
    })
}
