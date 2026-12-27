//! Local, line-delimited MCP over stdio. A single tool worker keeps mutations
//! ordered. The reader remains available for pings and cancellation signals.
mod catalog;
mod paths;
mod tools;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const MAX_INPUT: usize = 1024 * 1024;
const MAX_REPLY: usize = 64 * 1024;
const SECONDS: u64 = 60;
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
type Pending = Mutex<BTreeMap<String, Arc<AtomicBool>>>;

struct Job {
    id: Value,
    params: Value,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn success(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn send<W: Write>(out: &Mutex<W>, reply: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&reply)?;
    if bytes.len() >= MAX_REPLY {
        bytes = serde_json::to_vec(&success(
            &reply["id"],
            tools::failure(
                "E_LIMIT",
                "Response exceeds 64 KiB. Request a smaller page.",
            ),
        ))?;
    }
    bytes.push(b'\n');
    let mut out = out.lock().map_err(|_| anyhow::anyhow!("E_IO: writer"))?;
    out.write_all(&bytes)?;
    out.flush()?;
    Ok(())
}

fn work<W: Write>(
    root: &Path,
    queue: mpsc::Receiver<Job>,
    pending: &Pending,
    output: &Mutex<W>,
) -> Result<()> {
    for job in queue {
        let result = std::panic::catch_unwind(|| {
            ronin_forge::with_cancellation(job.cancel.clone(), job.deadline, || {
                let result = tools::call(root, &job.params)?;
                ronin_forge::check_cancel()?;
                Ok(result)
            })
        });
        let result = match result {
            Ok(Ok(value)) => value,
            Ok(Err(e)) => {
                let message = format!("{e:#}").replace(root.to_string_lossy().as_ref(), ".");
                tools::failure(&ronin_forge::error_code(&e), &message)
            }
            Err(_) => tools::failure("E_INTERNAL", "Tool failed unexpectedly"),
        };
        pending.lock().unwrap().remove(&job.id.to_string());
        if !job.cancel.load(Ordering::Acquire) {
            send(output, success(&job.id, result))?;
        }
    }
    Ok(())
}

#[derive(PartialEq)]
enum Phase {
    Start,
    Negotiated,
    Ready,
}

struct Session<'a> {
    queue: mpsc::SyncSender<Job>,
    pending: &'a Pending,
    phase: Phase,
}

impl Session<'_> {
    fn receive(&mut self, mut req: Value) -> Option<Value> {
        let id = &req["id"];
        let method = req["method"].as_str();
        if req["jsonrpc"] != "2.0" || method.is_none() {
            return Some(error(&Value::Null, -32600, "Invalid Request"));
        }
        let method = method?;
        let params = &req["params"];
        if req.get("id").is_none() {
            match method {
                "notifications/initialized" if self.phase == Phase::Negotiated => {
                    self.phase = Phase::Ready
                }
                "notifications/cancelled" => {
                    if let Some(flag) = self
                        .pending
                        .lock()
                        .unwrap()
                        .get(&params["requestId"].to_string())
                    {
                        flag.store(true, Ordering::Release);
                    }
                }
                _ => (),
            }
            return None;
        }
        if !(id.is_i64() || id.is_u64() || id.as_str().is_some_and(|s| s.len() <= 128)) {
            return Some(error(&Value::Null, -32600, "Invalid request ID"));
        }
        if !params.is_object() && !params.is_null() {
            return Some(error(id, -32602, "Invalid params"));
        }
        let key = id.to_string();
        if self.pending.lock().unwrap().contains_key(&key) {
            return Some(error(id, -32600, "Duplicate request ID"));
        }
        let value = match method {
            "ping" => json!({}),
            "initialize" if self.phase == Phase::Start => {
                let Some(version) = params["protocolVersion"].as_str() else {
                    return Some(error(id, -32602, "Missing protocolVersion"));
                };
                let version = if VERSIONS.contains(&version) {
                    version
                } else {
                    VERSIONS[0]
                };
                self.phase = Phase::Negotiated;
                json!({
                    "protocolVersion":version,"serverInfo":{"name":"ronin-forge","version":env!("CARGO_PKG_VERSION")},
                    "capabilities":{"tools":{"listChanged":false},"resources":{"subscribe":false,"listChanged":false}},
                    "instructions":"Use root-relative paths. Discover contracts and examples with resources/list. Inspect before applying a batch."
                })
            }
            "initialize" => return Some(error(id, -32600, "Already initialized")),
            _ if self.phase != Phase::Ready => {
                return Some(error(
                    id,
                    -32002,
                    "Initialize and send notifications/initialized first",
                ));
            }
            "tools/list" => json!({"tools":catalog::tools()}),
            "resources/templates/list" => json!({"resourceTemplates":[]}),
            "resources/list" => {
                let entries=catalog::RESOURCES.iter().map(|(uri,name,_)|json!({"uri":uri,"name":name,"mimeType":"application/json"})).collect::<Vec<_>>();
                json!({"resources":entries})
            }
            "resources/read" => {
                let Some((uri, _, text)) = catalog::RESOURCES
                    .iter()
                    .find(|(uri, _, _)| params["uri"] == *uri)
                else {
                    return Some(error(id, -32002, "Resource not found"));
                };
                json!({"contents":[{"uri":uri,"text":text,"mimeType":"application/json"}]})
            }
            "tools/call" => {
                if !params["name"].is_string() {
                    return Some(error(id, -32602, "Missing tool name"));
                }
                let cancel = Arc::new(AtomicBool::new(false));
                let id = id.clone();
                let job = Job {
                    id: id.clone(),
                    params: req["params"].take(),
                    cancel: cancel.clone(),
                    deadline: Instant::now() + Duration::from_secs(SECONDS),
                };
                let mut pending = self.pending.lock().unwrap();
                if pending.len() >= 16 {
                    return Some(success(
                        &id,
                        tools::failure("E_LIMIT", "Too many pending requests"),
                    ));
                }
                pending.insert(key.clone(), cancel);
                if self.queue.try_send(job).is_err() {
                    pending.remove(&key);
                    return Some(success(
                        &id,
                        tools::failure("E_LIMIT", "Tool queue unavailable"),
                    ));
                }
                return None;
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(success(id, value))
    }
}

fn transport<R: BufRead, W: Write + Send>(root: &Path, mut input: R, output: W) -> Result<()> {
    let root = paths::root(root)?;
    let pending = Mutex::new(BTreeMap::new());
    let output = Mutex::new(output);
    let (queue, rx) = mpsc::sync_channel(16);
    std::thread::scope(|scope| -> Result<()> {
        let worker = scope.spawn(|| work(&root, rx, &pending, &output));
        let mut session = Session {
            queue,
            pending: &pending,
            phase: Phase::Start,
        };
        let mut line = Vec::new();
        loop {
            line.clear();
            let n = input
                .by_ref()
                .take(MAX_INPUT as u64 + 1)
                .read_until(b'\n', &mut line)?;
            if n == 0 {
                break;
            }
            if n > MAX_INPUT {
                if line.last() != Some(&b'\n') {
                    input.skip_until(b'\n')?;
                }
                send(
                    &output,
                    error(&Value::Null, -32600, "E_LIMIT: line exceeds 1 MiB"),
                )?;
                continue;
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let reply = match ronin_gltf::parse_json(&line) {
                Ok(req) => session.receive(req),
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            };
            if let Some(reply) = reply {
                send(&output, reply)?;
            }
        }
        drop(session);
        worker
            .join()
            .ok()
            .context("E_INTERNAL: MCP worker stopped")?
    })
}

pub fn serve(root: &Path) -> Result<()> {
    transport(root, io::stdin().lock(), io::stdout())
}

#[cfg(test)]
mod tests;
