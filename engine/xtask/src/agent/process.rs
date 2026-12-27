//! Black-box clients. All child stdout is reserved for JSON and JSON-RPC.
use super::{Client, TOOLS, check};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Seek, Write},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_MESSAGE: u64 = 8 << 20;

fn wait(child: &mut Child) -> Result<ExitStatus> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if started.elapsed() >= TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("E_TIMEOUT: client process did not terminate");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) struct Rpc<'a> {
    bin: &'a Path,
    root: &'a Path,
    read_only: bool,
    stopped: bool,
}

impl<'a> Rpc<'a> {
    pub fn new(bin: &'a Path, root: &'a Path, read_only: bool) -> Self {
        Self {
            bin,
            root,
            read_only,
            stopped: false,
        }
    }

    fn invoke(&self, tool: &str, args: Option<&Value>) -> Result<Value> {
        let mut output = tempfile::tempfile()?;
        let mut command = Command::new(self.bin);
        command.arg("--root").arg(self.root).args(["rpc", tool]);
        if args.is_some() {
            command.args(["--args", "-"]);
        }
        command.arg("--json");
        if self.read_only {
            command.arg("--read-only");
        }
        let mut child = command
            .stdout(output.try_clone()?)
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take()
            && let Some(value) = args
        {
            serde_json::to_writer(&mut stdin, value)?;
        }
        let status = wait(&mut child)?;
        output.rewind()?;
        let mut bytes = vec![];
        output.take(MAX_MESSAGE + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_MESSAGE, "E_LIMIT: RPC response");
        let data: Value = serde_json::from_slice(&bytes).with_context(|| {
            format!(
                "E_RPC: {tool} {status}: {}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(512)])
            )
        })?;
        ensure!(
            data["ok"].as_bool() == Some(status.success())
                && status
                    .code()
                    .is_some_and(|c| c == 0 || (2..=7).contains(&c)),
            "E_RPC: {tool} {status}: {data}"
        );
        Ok(data)
    }

    pub fn send(&self, tool: &str, args: &Value) -> Result<Value> {
        self.invoke(tool, Some(args))
    }

    pub fn ping(&self) -> Result<u32> {
        let data = self.invoke("ping", None)?;
        let pid = data["result"]["pid"]
            .as_u64()
            .context("E_RPC: ping failed")?;
        let pid = u32::try_from(pid)?;
        ensure!(
            pid > 1 && pid != std::process::id(),
            "E_RPC: invalid daemon pid"
        );
        Ok(pid)
    }

    /// Terminate only the daemon started for the isolated fixture. Check its
    /// process identity before sending the signal, then require a new PID.
    pub fn reconnect(&self) -> Result<()> {
        let pid = self.ping()?;
        let id = pid.to_string();
        #[cfg(unix)]
        {
            let process = Command::new("ps")
                .args(["-ww", "-p", &id, "-o", "command="])
                .output()?;
            let line = String::from_utf8(process.stdout)?;
            ensure!(
                process.status.success()
                    && line.contains(self.bin.to_str().context("binary name")?)
                    && line.contains(self.root.to_str().context("root name")?),
                "E_RPC: daemon PID does not match the test fixture"
            );
            ensure!(
                Command::new("kill")
                    .args(["-KILL", &id])
                    .status()?
                    .success(),
                "E_RPC: daemon termination failed"
            );
        }
        #[cfg(windows)]
        {
            let script = "$p=Get-CimInstance Win32_Process -Filter ('ProcessId='+$env:RONIN_TEST_PID); if(!$p -or $p.ExecutablePath -ne $env:RONIN_TEST_BIN -or !$p.CommandLine.Contains($env:RONIN_TEST_ROOT)){exit 2}; Stop-Process -Id $p.ProcessId -Force -ErrorAction Stop";
            ensure!(
                Command::new("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", script])
                    .env("RONIN_TEST_PID", &id)
                    .env("RONIN_TEST_BIN", self.bin)
                    .env("RONIN_TEST_ROOT", self.root)
                    .status()?
                    .success(),
                "E_RPC: daemon termination failed"
            );
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
            if self.ping().is_ok_and(|new| new != pid) {
                return Ok(());
            }
        }
        bail!("E_RPC: did not reconnect after abrupt server exit")
    }

    pub fn close(mut self) -> Result<()> {
        let data = self.invoke("shutdown", None)?;
        ensure!(data["ok"] == true, "E_RPC: shutdown failed {data}");
        self.stopped = true;
        Ok(())
    }
}
impl Drop for Rpc<'_> {
    fn drop(&mut self) {
        if !self.stopped {
            let _ = self.invoke("shutdown", None);
        }
    }
}
impl Client for Rpc<'_> {
    fn call(&mut self, name: &str, args: &Value) -> Result<Value> {
        self.send(name, args)
    }
}

pub(super) struct Mcp {
    child: Child,
    lines: Receiver<Result<Value>>,
    request_id: u64,
    cancelled: Option<u64>,
    pub names: Vec<String>,
}

impl Mcp {
    pub fn open(bin: &Path, root: &Path, read_only: bool, expiry: bool) -> Result<Self> {
        let mut command = Command::new(bin);
        command.arg("--root").arg(root).args(["mcp", "--stdio"]);
        if read_only {
            command.arg("--read-only");
        }
        if expiry {
            command.env("RONIN_SESSION_TTL_MS", "1000");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let out = child.stdout.take().context("E_MCP: missing output")?;
        let (tx, lines) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(out);
            loop {
                let mut bytes = vec![];
                let line = (|| -> Result<Value> {
                    let n = reader
                        .by_ref()
                        .take(MAX_MESSAGE + 1)
                        .read_until(b'\n', &mut bytes)?;
                    ensure!(
                        n > 0 && n as u64 <= MAX_MESSAGE,
                        "E_MCP: unexpected EOF or oversized response"
                    );
                    serde_json::from_slice(&bytes).context("E_MCP: invalid JSON on stdout")
                })();
                let failed = line.is_err();
                if tx.send(line).is_err() || failed {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            lines,
            request_id: 0,
            cancelled: None,
            names: vec![],
        };
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"ronin-acceptance","version":"1.0"}
            }),
        )?;
        ensure!(
            init["protocolVersion"] == "2025-11-25" && init["capabilities"]["tools"].is_object(),
            "E_MCP: missing negotiated tools {init}"
        );
        client.write(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let tools = client.request("tools/list", json!({}))?;
        for desc in tools["tools"]
            .as_array()
            .context("E_MCP: tools/list missing tools")?
        {
            ensure!(
                desc["inputSchema"].is_object(),
                "E_MCP: missing tool schema"
            );
            client.names.push(
                desc["name"]
                    .as_str()
                    .context("E_MCP: tool name")?
                    .to_owned(),
            );
        }
        client.names.sort();
        ensure!(
            client.names.windows(2).all(|pair| pair[0] != pair[1]),
            "E_MCP: duplicate tool"
        );
        if !read_only {
            for name in TOOLS {
                ensure!(
                    client.names.iter().any(|s| s == name),
                    "E_MCP: {name} not advertised"
                );
            }
        }
        Ok(client)
    }

    fn write(&mut self, msg: &Value) -> Result<()> {
        let mut stdin = self.child.stdin.as_mut().context("E_MCP: no stdin")?;
        serde_json::to_writer(&mut stdin, msg)?;
        stdin.write_all(b"\n")?;
        stdin.flush()?;
        Ok(())
    }

    fn start(&mut self, method: &str, params: Value) -> Result<()> {
        self.request_id += 1;
        self.write(&json!({"jsonrpc":"2.0","id":self.request_id,"method":method,"params":params}))
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.start(method, params)?;
        let started = Instant::now();
        loop {
            let msg = self
                .lines
                .recv_timeout(TIMEOUT.saturating_sub(started.elapsed()))
                .with_context(|| format!("E_MCP: timeout on {method}"))??;
            ensure!(msg["jsonrpc"] == "2.0", "E_MCP: invalid envelope");
            if msg["method"]
                .as_str()
                .is_some_and(|n| n.starts_with("notifications/"))
            {
                continue;
            }
            let id = msg["id"]
                .as_u64()
                .context("E_MCP: unexpected response ID")?;
            if Some(id) == self.cancelled {
                self.cancelled = None;
                continue;
            }
            ensure!(
                id == self.request_id && msg["result"].is_object(),
                "E_MCP: {method} failed {msg}"
            );
            return Ok(msg["result"].clone());
        }
    }

    pub fn cancel_and_probe(&mut self, args: Value) -> Result<()> {
        self.start("tools/call", json!({"name":"ronin_test","arguments":args}))?;
        self.cancelled = Some(self.request_id);
        self.write(&json!({"jsonrpc":"2.0","method":"notifications/cancelled",
            "params":{"requestId":self.request_id,"reason":"cancelled by E10 test"}}))?;
        check(
            "ronin_help",
            self.call("ronin_help", &json!({"name":"input"}))?,
        )?;
        Ok(())
    }

    pub fn close(mut self) -> Result<()> {
        drop(self.child.stdin.take());
        let status = wait(&mut self.child)?;
        ensure!(status.success(), "E_MCP: server exit {status}");
        Ok(())
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Client for Mcp {
    fn call(&mut self, name: &str, args: &Value) -> Result<Value> {
        let result = self.request("tools/call", json!({"name":name,"arguments":args}))?;
        let data = &result["structuredContent"];
        ensure!(
            data["ok"].as_bool() == Some(result["isError"] != true),
            "E_MCP: inconsistent structured response for {name}: {result}"
        );
        Ok(data.clone())
    }
}
