use super::{
    snapshot::{BLOCKED, PROBE, Snapshot},
    *,
};
use anyhow::{Context, bail, ensure};
use serde_json::json;
use std::{
    env, fs,
    io::{self, Read},
    process::{Child, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const SANDBOX: &str = "/usr/bin/sandbox-exec";
const MARKER: &str = "RONIN_SANDBOX_CHILD";
const TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT: u64 = 2 << 20;

/// Called by the private child subcommand before any project data is parsed.
/// Validate an actual denied open of a sibling created by our parent, plus
/// denied write access to a known regular file inside the read-only tree.
pub fn check_child(root: &Path) -> Result<()> {
    ensure!(
        env::var(MARKER).as_deref() == Ok("1"),
        "E_SANDBOX_REQUIRED: private command"
    );
    let inside = root.join(PROBE);
    ensure!(
        fs::metadata(&inside).is_ok_and(|m| m.is_file() && m.len() == 6)
            && fs::read(&inside).is_ok_and(|b| b == b"inside")
            && fs::File::open(root.join("..").join(BLOCKED))
                .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
            && fs::OpenOptions::new()
                .write(true)
                .open(inside)
                .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
        "E_SANDBOX_REQUIRED: confinement test failed"
    );
    Ok(())
}

fn command(project: &Path) -> Result<Command> {
    ensure!(
        Path::new(SANDBOX).is_file(),
        "E_SANDBOX_UNAVAILABLE: sandbox-exec is missing"
    );
    let binary = env::current_exe()?.canonicalize()?;
    let parameter = |key: &str, path: &Path| {
        let mut arg = std::ffi::OsString::from(key);
        arg.push(path);
        arg
    };
    let mut command = Command::new(SANDBOX);
    command
        .env_clear()
        .env(MARKER, "1")
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .arg("-D")
        .arg(parameter("PROJECT=", project))
        .arg("-D")
        .arg(parameter("EXECUTABLE=", &binary))
        .arg("-p")
        .arg(include_str!("policy.sb"))
        .arg(binary);
    Ok(command)
}

struct Reap(Child);
impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
fn execute(command: &mut Command, timeout: Duration, limit: u64) -> Result<(ExitStatus, Vec<u8>)> {
    execute_with(command, timeout, limit, &AtomicBool::new(false), |_| {})
}

fn execute_with(
    command: &mut Command,
    timeout: Duration,
    limit: u64,
    cancel: &AtomicBool,
    spawned: impl FnOnce(u32),
) -> Result<(ExitStatus, Vec<u8>)> {
    ensure!(
        !cancel.load(Ordering::Acquire),
        "E_CANCELLED: cancelled before launch"
    );
    let start = Instant::now();
    let mut child = Reap(
        command
            .spawn()
            .context("E_SANDBOX_UNAVAILABLE: launch failed")?,
    );
    spawned(child.0.id());
    let stdout = child
        .0
        .stdout
        .take()
        .context("E_SANDBOX_CHILD: missing pipe")?;
    let (tx, overrun) = std::sync::mpsc::sync_channel(1);
    let output = thread::Builder::new()
        .name("ronin-sandbox-pipe".into())
        .spawn(move || {
            let mut data = vec![];
            stdout.take(limit + 1).read_to_end(&mut data)?;
            if data.len() as u64 > limit {
                let _ = tx.send(());
            }
            io::Result::Ok(data)
        })?;
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            drop(child);
            let _ = output.join();
            bail!("E_CANCELLED: worker cancelled");
        }
        if start.elapsed() >= timeout {
            drop(child);
            let _ = output.join();
            bail!("E_SANDBOX_TIMEOUT: wall time exceeded");
        }
        if overrun.try_recv().is_ok() {
            drop(child);
            let _ = output.join();
            bail!("E_SANDBOX_LIMIT: output exceeds {limit} bytes");
        }
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(4));
    };
    let data = output
        .join()
        .map_err(|_| anyhow::anyhow!("E_SANDBOX_CHILD: pipe failed"))??;
    ensure!(
        data.len() as u64 <= limit,
        "E_SANDBOX_LIMIT: output exceeds {limit} bytes"
    );
    Ok((status, data))
}

/// Run only a precompiled scenario. No fallback runs the requested script in
/// the calling process when the operating system policy is missing or fails.
pub fn run(root: &Path, scenario: &str) -> Result<Value> {
    let snapshot = Snapshot::new(root, scenario)?;
    staged(
        &snapshot,
        scenario,
        TIMEOUT,
        OUTPUT,
        &AtomicBool::new(false),
        |_| {},
    )
}

/// Launch exactly the already fingerprinted copy. No second read of the
/// caller's checkout occurs between job validation and entering the policy.
pub(crate) fn staged(
    snapshot: &Snapshot,
    scenario: &str,
    timeout: Duration,
    limit: u64,
    cancel: &AtomicBool,
    spawned: impl FnOnce(u32),
) -> Result<Value> {
    let mut child = command(&snapshot.root)?;
    child.args([
        "sandbox-child",
        "--scenario",
        scenario,
        "--root",
        ".",
        "--json",
    ]);
    let (status, data) = execute_with(&mut child, timeout, limit, cancel, spawned)?;
    ensure!(
        !data.is_empty(),
        "E_SANDBOX_UNAVAILABLE: child could not enter the restricted runtime ({status})"
    );
    let mut reply: Value =
        serde_json::from_slice(&data).context("E_SANDBOX_PROTOCOL: invalid JSON")?;
    ensure!(
        reply["schema_version"] == 1 && reply["ok"].as_bool() == Some(status.success()),
        "E_SANDBOX_PROTOCOL: inconsistent exit status"
    );
    if !reply["result"].is_object() {
        let code = reply["code"].as_str().unwrap_or("E_SANDBOX_CHILD");
        let description = reply["diagnostics"][0]["message"]
            .as_str()
            .unwrap_or("scenario failed");
        bail!(
            "{code}: {}",
            description.chars().take(1024).collect::<String>()
        );
    }
    let mut report = reply["result"].take();
    ensure!(
        report["scenario"] == scenario && report["ok"] == reply["ok"],
        "E_SANDBOX_PROTOCOL: inconsistent scenario"
    );
    report["isolation"] = json!({"backend":"sandbox-exec","ephemeral":true,"read_only":true,
        "network":false,"inherited_env":false,"copied_files":snapshot.files,"copied_bytes":snapshot.bytes,
        "timeout_ms":timeout.as_millis(),"max_output_bytes":limit});
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    fn project() -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let base = dir.path();
        for (name, content) in [
            ("ronin.toml", "[project]"),
            ("scripts/game.json", "{}"),
            ("src/main.ts", "type A=1;"),
            ("tests/basic.json", "{}"),
            ("assets/manifest.json", r#"{"assets":[]}"#),
            ("assets/source/private.glb", "excluded"),
            ("src/.env", "exclude"),
            ("tests/other.json", "{}"),
        ] {
            let path = base.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, content)?;
        }
        Ok(dir)
    }

    #[test]
    fn stage_excludes_unrelated_files_and_rejects_links_and_escape() -> Result<()> {
        let dir = project()?;
        let root = dir.path();
        let isolated = Snapshot::new(root, "basic")?;
        assert!(!isolated.root.join("assets/source").exists());
        assert!(!isolated.root.join("tests/other.json").exists());
        assert!(!isolated.root.join("src/.env").exists());
        assert!(isolated.root.join("src/main.ts").is_file());
        assert!(Snapshot::new(root, "../basic").is_err());
        let path = isolated.root.clone();
        drop(isolated);
        assert!(!path.exists());
        symlink(root.join("src/main.ts"), root.join("src/link.ts"))?;
        assert!(Snapshot::new(root, "basic").is_err());
        fs::remove_file(root.join("src/link.ts"))?;
        fs::write(
            root.join("assets/manifest.json"),
            r#"{"assets":[{"glb":"assets/../../private.glb","manifest":"assets/x.json"}]}"#,
        )?;
        assert!(Snapshot::new(root, "basic").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires the macOS sandbox"]
    fn restricted_child_has_a_wall_deadline_and_bounded_stdout() -> Result<()> {
        let base = project()?;
        let snapshot = Snapshot::new(base.path(), "basic")?;
        let mut cmd = command(&snapshot.root)?;
        cmd.arg("--list");
        let timeout = execute(&mut cmd, Duration::ZERO, OUTPUT).unwrap_err();
        assert!(
            timeout.to_string().starts_with("E_SANDBOX_TIMEOUT"),
            "{timeout}"
        );
        let overflow = execute(&mut cmd, TIMEOUT, 8).unwrap_err();
        assert!(
            overflow.to_string().starts_with("E_SANDBOX_LIMIT"),
            "{overflow}"
        );
        Ok(())
    }

    // Re-enter the same test binary under the same profile as the CLI.
    // Both paths used for the positive and negative reads are test fixtures.
    #[test]
    #[ignore = "requires the macOS sandbox"]
    fn operating_system_denies_sibling_read_and_project_writes() -> Result<()> {
        if env::var_os(MARKER).is_some() {
            check_child(Path::new("."))?;
            assert_eq!(fs::read("src/main.ts")?, b"type A=1;");
            assert!(env::var_os("PATH").is_none() && env::var_os("HOME").is_none());
            assert!(fs::write("new.txt", "denied").is_err());
            println!("read barrier verified");
            return Ok(());
        }
        let project = project()?;
        let stage = Snapshot::new(project.path(), "basic")?;
        assert_eq!(fs::read(stage.root.join("..").join(BLOCKED))?, b"outside");
        let mut cmd = command(&stage.root)?;
        cmd.args([
            "--ignored",
            "--nocapture",
            "--test-threads=1",
            "operating_system_denies_sibling_read_and_project_writes",
        ]);
        let (status, out) = execute(&mut cmd, TIMEOUT, OUTPUT)?;
        let text = String::from_utf8(out)?;
        assert!(
            status.success() && text.contains("read barrier verified"),
            "{status}: {text}"
        );
        assert!(!stage.root.join("new.txt").exists());
        Ok(())
    }
}
