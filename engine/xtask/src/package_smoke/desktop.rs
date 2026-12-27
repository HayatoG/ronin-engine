use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PROFILE: &str = include_str!("offline.sb");

pub(super) struct Desktop {
    pub install: PathBuf,
    pub home: PathBuf,
    pub inputs: PathBuf,
    pub project: PathBuf,
    tools: PathBuf,
    repository: PathBuf,
    original_home: PathBuf,
    empty: PathBuf,
    temporary: PathBuf,
    launch: PathBuf,
}

impl Desktop {
    pub fn new(base: &Path, tools: &Path, id: &str) -> Result<Self> {
        let directory = |name: &str| -> Result<PathBuf> {
            let p = base.join(name);
            fs::create_dir(&p)?;
            Ok(p.canonicalize()?)
        };
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?;
        let original_home =
            PathBuf::from(std::env::var_os("HOME").context("E_HOME: no user directory")?)
                .canonicalize()?;
        ensure!(
            !base.starts_with(&repository) && !base.starts_with(&original_home),
            "E_TEMP: choose independent storage"
        );
        Ok(Self {
            install: directory("Jogos locais 桜")?.join(format!("Edição de teste {id}")),
            home: directory("Usuário temporário")?,
            inputs: base.join("inputs.json"),
            project: directory("Authoring")?,
            tools: tools.canonicalize()?,
            repository,
            original_home,
            empty: directory("empty-path")?,
            temporary: directory("temporary")?,
            launch: directory("empty-launcher")?,
        })
    }

    pub fn save(&self, id: &str) -> PathBuf {
        self.home
            .join("Library/Application Support/Ronin")
            .join(id)
            .join("save.json")
    }

    fn command(&self, exe: &Path) -> Result<Command> {
        let exe = exe.canonicalize()?;
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.current_dir(&self.launch)
            .env_clear()
            .env("HOME", &self.home)
            .env("CFFIXED_USER_HOME", &self.home)
            .env("TMPDIR", &self.temporary)
            .env("PATH", &self.empty)
            .env("LANG", "en_US.UTF-8")
            .stdin(Stdio::null());
        let package = self.install.canonicalize()?;
        for (name, path) in [
            ("EXECUTABLE", &exe),
            ("PROJECT", &self.project),
            ("TOOLS", &self.tools),
            ("REPOSITORY", &self.repository),
            ("ORIGINAL_HOME", &self.original_home),
            ("PACKAGE", &package),
        ] {
            let mut arg = OsString::from(name);
            arg.push("=");
            arg.push(path);
            cmd.arg("-D").arg(arg);
        }
        cmd.arg("-p").arg(PROFILE).arg(exe);
        Ok(cmd)
    }

    /// A positive and two negative reads distinguish confinement from a
    /// broken launcher. No network request is sent, even for the probe.
    pub fn policy(&self) -> Result<Value> {
        let cat = Path::new("/bin/cat");
        let allowed = self.install.join("LEIA-ME.txt");
        let result = self.command(cat)?.arg(&allowed).output()?;
        ensure!(
            result.status.success() && result.stdout == fs::read(allowed)?,
            "E_SANDBOX: cannot read package"
        );
        for blocked in [
            self.project.join("ronin.toml"),
            self.repository.join("engine/Cargo.toml"),
        ] {
            ensure!(blocked.is_file(), "E_SANDBOX: missing fixture");
            let result = self.command(cat)?.arg(blocked).output()?;
            let reason = String::from_utf8_lossy(&result.stderr);
            ensure!(
                !result.status.success()
                    && result.stdout.is_empty()
                    && (reason.contains("Operation not permitted")
                        || reason.contains("Permission denied")),
                "E_SANDBOX: source access was not denied"
            );
        }
        ensure!(
            self.home.read_dir()?.next().is_none() && self.empty.read_dir()?.next().is_none(),
            "E_SANDBOX: initial home or PATH has files"
        );
        Ok(
            json!({"backend":"sandbox-exec","network":false,"repository_read":false,
            "project_read":false,"package_writable":false,"clean_home":true,"path_empty":true,
            "policy_blake3":blake3::hash(PROFILE.as_bytes()).to_hex().to_string()}),
        )
    }

    fn player(&self, arguments: &[&str], inputs: bool) -> Result<(bool, Value)> {
        let mut cmd = self.command(&self.install.join("ronin-player"))?;
        cmd.args(arguments).arg("--json");
        if inputs {
            cmd.arg("--inputs").arg(&self.inputs);
        }
        let mut output = tempfile::tempfile()?;
        let mut diagnostic = tempfile::tempfile()?;
        let mut child = cmd
            .stdout(output.try_clone()?)
            .stderr(diagnostic.try_clone()?)
            .spawn()?;
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(90) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("E_TIMEOUT: player {arguments:?}");
            }
            thread::sleep(Duration::from_millis(50));
        };
        output.rewind()?;
        diagnostic.rewind()?;
        let mut stderr = String::new();
        diagnostic.take(4096).read_to_string(&mut stderr)?;
        let response = serde_json::from_reader(output.take(1 << 20))
            .with_context(|| format!("E_PLAYER: exit {status}, {stderr}"))?;
        Ok((status.success(), response))
    }

    pub fn reject(&self, code: &str) -> Result<()> {
        let (success, body) = self.player(&["--headless", "--frames", "1"], false)?;
        ensure!(
            !success
                && body["ok"] == false
                && (body["code"] == code
                    || body["error"].as_str().is_some_and(|e| e.contains(code))),
            "E_PLAYER: expected {code}, got {body}"
        );
        Ok(())
    }

    pub fn play(&self, load: bool, ticks: u64, build: &Value) -> Result<Value> {
        let mut args = vec![
            "--width",
            "960",
            "--height",
            "540",
            "--silent",
            "--expect-victory",
        ];
        if load {
            args.push("--load");
        } else {
            args.extend(["--save-at", "130"]);
        }
        let (success, body) = self.player(&args, true)?;
        ensure!(
            success
                && body["ok"] == true
                && body["package"]["verified"] == true
                && body["package"]["engine_version"] == env!("CARGO_PKG_VERSION")
                && body["package"]["game_version"] == build["game_version"]
                && body["package"]["project_id"] == build["project_id"]
                && body["backend"] == "Metal"
                && body["frames"].as_u64().is_some_and(|n| n > 1)
                && body["game"]["tick"] == ticks
                && body["game"]["flags"]["victory"] == true,
            "E_DESKTOP: packaged playthrough failed {body}"
        );
        let slot = &body[if load { "load" } else { "save" }];
        ensure!(
            slot["tick"] == 130 && slot["ok"] == true && (!load || slot["recovered"] == false),
            "E_SAVE: expected user save at tick 130, got {slot}"
        );
        Ok(
            json!({"backend":body["backend"],"adapter":body["adapter"],"frames":body["frames"],
             "width":body["width"],"height":body["height"],"game":body["game"],
             "save":body["save"],"load":body["load"],"package":body["package"]}),
        )
    }
}
