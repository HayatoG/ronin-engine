//! Process-level proof of the selective edit. The client knows no fixture IDs.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

fn executable() -> Result<PathBuf> {
    if let Some(path) = env::var_os("RONIN_FORGE_BIN") {
        return Ok(PathBuf::from(path).canonicalize()?);
    }
    // Cargo reports the actual executable even with a relative CARGO_TARGET_DIR,
    // an explicit cross compilation target or a local build.target-dir setting.
    let build = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "-p",
            "ronin-cli",
            "--message-format=json-render-diagnostics",
        ])
        .output()?;
    ensure!(
        build.status.success(),
        "build: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    for line in build
        .stdout
        .split(|&byte| byte == b'\n')
        .filter(|l| !l.is_empty())
    {
        let message: Value = serde_json::from_slice(line)?;
        if message["reason"] == "compiler-artifact"
            && message["target"]["name"] == "ronin-forge"
            && let Some(path) = message["executable"].as_str()
        {
            return Ok(PathBuf::from(path).canonicalize()?);
        }
    }
    anyhow::bail!("Cargo did not report the ronin-forge executable")
}

use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const VERSION: &str = "2025-11-25";
const PROJECT: &str = "chest.forge.json";
const RECIPE: &str = include_str!("../../examples/chest/chest.forge.json");

struct Session {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<Result<Vec<u8>>>,
    requests: u32,
    calls: u32,
    sent: usize,
    received: usize,
    peak_sample: Option<u64>,
    trace: Vec<Value>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.input.take();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Session {
    fn start(exe: &Path, root: &Path) -> Result<Self> {
        let mut child = Command::new(exe)
            .args(["mcp", "--stdio", "--root"])
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take();
        let mut reader = BufReader::new(child.stdout.take().context("missing MCP stdout")?);
        let (tx, lines) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                match Read::by_ref(&mut reader)
                    .take(1024 * 1024)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(_) if line.ends_with(b"\n") => {
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {
                        let _ = tx.send(Err(anyhow::anyhow!("MCP line truncated or over 1 MiB")));
                        break;
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.into()));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            input,
            lines,
            requests: 0,
            calls: 0,
            sent: 0,
            received: 0,
            peak_sample: None,
            trace: vec![],
        })
    }
    fn send(&mut self, msg: Value) -> Result<()> {
        let mut line = serde_json::to_vec(&msg)?;
        line.push(b'\n');
        let pipe = self.input.as_mut().context("closed MCP stdin")?;
        pipe.write_all(&line)?;
        pipe.flush()?;
        self.sent += line.len();
        Ok(())
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.requests += 1;
        let started = Instant::now();
        let sent = self.sent;
        self.send(json!({"jsonrpc":"2.0","id":self.requests,"method":method,"params":params}))?;
        let line = self
            .lines
            .recv_timeout(Duration::from_secs(65))
            .context("MCP timeout or EOF")??;
        self.received += line.len();
        let msg: Value = serde_json::from_slice(&line).context("non-protocol data on stdout")?;
        ensure!(
            msg["jsonrpc"] == "2.0" && msg["id"] == self.requests && msg["result"].is_object(),
            "invalid MCP response to {method}: {msg}"
        );
        self.trace.push(json!({"id":self.requests,"method":method,"tool":params.get("name"),
            "sent_bytes":self.sent-sent,"received_bytes":line.len(),"elapsed_us":started.elapsed().as_micros()}));
        if let Some(sample) = resident_bytes(self.child.id()) {
            self.peak_sample = Some(self.peak_sample.unwrap_or(0).max(sample));
        }
        Ok(msg["result"].clone())
    }
    fn tool(&mut self, name: &str, args: Value, error: bool) -> Result<Value> {
        self.calls += 1;
        let result = self.request("tools/call", json!({"name":name,"arguments":args}))?;
        let data = &result["structuredContent"];
        ensure!(
            data["ok"] == !error && result["isError"].as_bool().unwrap_or(false) == error,
            "unexpected {name} response: {result}"
        );
        Ok(data.clone())
    }
    fn close(&mut self) -> Result<()> {
        self.input.take();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait()? {
                ensure!(status.success(), "MCP exit {status}");
                ensure!(
                    matches!(
                        self.lines.recv_timeout(Duration::from_secs(1)),
                        Err(mpsc::RecvTimeoutError::Disconnected)
                    ),
                    "unexpected output after final MCP response"
                );
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "MCP server did not stop after EOF"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn resident_bytes(pid: u32) -> Option<u64> {
    if !cfg!(unix) {
        return None;
    }
    let result = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    std::str::from_utf8(&result.stdout)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

fn save(path: &Path, record: &Value) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().context("missing directory")?)?;
    serde_json::to_writer_pretty(&mut temp, record)?;
    temp.persist_noclobber(path)?;
    Ok(())
}

fn cli(bin: &Path, dir: &Path, args: &[&str]) -> Result<Value> {
    let output = Command::new(bin)
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()?;
    let message: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(
        output.status.success() && message["ok"] == true,
        "CLI {args:?}: {message}"
    );
    Ok(message)
}

pub fn demo(out: &Path) -> Result<()> {
    let exe = executable()?;
    let dir = xtask::output_dir(out)?;
    let project = dir.join(PROJECT);
    let copy = dir.join("cli");
    fs::create_dir(&copy)?;
    // A writable sibling owned by this run makes an escape test unambiguous.
    let sibling = tempfile::tempdir_in(dir.parent().context("no parent")?)?;
    let escape = format!(
        "../{}/forbidden.glb",
        sibling
            .path()
            .file_name()
            .context("missing name")?
            .to_string_lossy()
    );
    let start = Instant::now();
    let mut s = Session::start(&exe, &dir.canonicalize()?)?;
    let init = s.request(
        "initialize",
        json!({"protocolVersion":VERSION,"capabilities":{},
        "clientInfo":{"name":"ronin-chest-demo","version":env!("CARGO_PKG_VERSION")}}),
    )?;
    ensure!(
        init["protocolVersion"] == VERSION && init["capabilities"]["tools"].is_object(),
        "MCP handshake: {init}"
    );
    s.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let tools = s.request("tools/list", json!({}))?;
    let offered = tools["tools"].as_array().context("missing tools")?;
    for name in [
        "forge_create",
        "forge_inspect",
        "forge_plan",
        "forge_apply",
        "forge_export",
        "forge_preview",
    ] {
        ensure!(
            offered
                .iter()
                .any(|v| v["name"] == name && v["inputSchema"].is_object()),
            "missing schema for {name}"
        );
    }
    let recipe: Value = serde_json::from_str(RECIPE)?;
    s.tool(
        "forge_create",
        json!({"recipe":recipe,"out":PROJECT}),
        false,
    )?;
    let initial = fs::read(&project)?;
    fs::File::create_new(copy.join(PROJECT))?.write_all(&initial)?;
    let info = s.tool("forge_inspect", json!({"input":PROJECT}), false)?;
    let rev = info["revision"]
        .as_str()
        .context("missing initial revision")?;
    let batch = json!({"schema_version":1,"expected_revision":rev,"policy":"strict",
        "operations":[{"op":"recipe.set_parameter","parameter":"lid_thickness_m","value":0.14}]});
    save(&dir.join("edit.json"), &batch)?;
    let args = json!({"project":PROJECT,"batch":batch});
    let plan = s.tool("forge_plan", args.clone(), false)?;
    ensure!(initial == fs::read(&project)?, "plan mutated the project");
    let applied = s.tool("forge_apply", args.clone(), false)?;
    ensure!(
        applied["revision"].is_string()
            && applied["revision"] != rev
            && applied["changed"].as_array().is_some_and(|c| !c.is_empty())
            && applied["changed"] == plan["changed"],
        "missing or inconsistent changes: {applied}"
    );
    let committed = fs::read(&project)?;
    let stale = s.tool("forge_apply", args, true)?;
    ensure!(
        stale.to_string().contains("E_REVISION_CONFLICT"),
        "unexpected stale response: {stale}"
    );
    let outside = s.tool(
        "forge_export",
        json!({"project":PROJECT,"policy":"strict","out":escape}),
        true,
    )?;
    ensure!(
        !sibling.path().join("forbidden.glb").try_exists()? && fs::read(&project)? == committed,
        "rejected request produced a side effect"
    );
    s.tool(
        "forge_export",
        json!({"project":PROJECT,"policy":"strict","out":"chest.glb"}),
        false,
    )?;
    let preview = s.tool(
        "forge_preview",
        json!({"input":"chest.glb","out":"views","size":256,
        "views":["front","side","top","iso"]}),
        false,
    )?;
    let summary = s.tool(
        "forge_inspect",
        json!({"input":"chest.glb","limit":1}),
        false,
    )?;
    let summary_bytes = serde_json::to_vec(&summary)?.len();
    s.close()?;
    let elapsed = start.elapsed();
    let via_cli = cli(&exe, &copy, &["apply", PROJECT, "--batch", "../edit.json"])?;
    ensure!(
        applied["changed"] == via_cli["changed"] && applied["revision"] == via_cli["revision"],
        "CLI and MCP diverged"
    );
    cli(
        &exe,
        &copy,
        &[
            "export",
            PROJECT,
            "--policy",
            "strict",
            "--out",
            "chest.glb",
        ],
    )?;
    let glb = fs::read(dir.join("chest.glb"))?;
    ensure!(
        glb == fs::read(copy.join("chest.glb"))? && glb.starts_with(b"glTF"),
        "GLB output mismatch"
    );
    let asset = ronin_forge::SourceAsset::parse(glb.as_slice())?;
    let full_bytes = serde_json::to_vec(&asset.inspect()?)?.len();
    for (view, size) in [
        ("front", 256),
        ("side", 256),
        ("top", 256),
        ("iso", 256),
        ("sheet", 512),
    ] {
        let bytes = fs::read(dir.join(format!("views/{view}.png")))?;
        ensure!(
            bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                && bytes.len() > 24
                && u32::from_be_bytes(bytes[16..20].try_into()?) == size
                && u32::from_be_bytes(bytes[20..24].try_into()?) == size,
            "invalid preview: {view}"
        );
    }
    let metrics = json!({"mcp_requests":s.requests,"tools_calls":s.calls,"notifications":1,
        "sent_bytes":s.sent,"received_bytes":s.received,"elapsed_us":elapsed.as_micros(),
        "peak_rss_sampled_bytes":s.peak_sample,"rss_method":"server ps rss after each response, lower bound on peak",
        "summary_json_bytes":summary_bytes,"full_inspection_json_bytes":full_bytes,"glb_bytes":glb.len(),"trace":s.trace});
    save(&dir.join("metrics.json"), &metrics)?;
    save(&dir.join("diff.json"), &applied)?;
    save(
        &dir.join("negative.json"),
        &json!({"revision":stale,"path":outside}),
    )?;
    save(&dir.join("preview.json"), &preview)?;
    let report = json!({"ok":true,"revision":applied["revision"],"changed":applied["changed"],
        "glb_blake3":asset.hash(),"cli_mcp_match":true,"metrics":metrics});
    save(&dir.join("summary.json"), &report)?;
    println!(
        "{}",
        json!({"ok":true,"directory":dir,"revision":applied["revision"],"metrics":metrics})
    );
    Ok(())
}
