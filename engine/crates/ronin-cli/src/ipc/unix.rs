use super::{
    frame,
    socket::{BOOT, Endpoint, POLL, Server},
};
use anyhow::{Context, Result, ensure};
use ronin_agent::reply;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read},
    net::Shutdown,
    os::unix::{net::UnixStream, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(300);
const MAX_WORKERS: usize = 16;
const RUNNING: u8 = 0;
const STOPPING: u8 = 1;
const CLOSED: u8 = 2;

type Reply = (u8, Value);
type Handler = dyn Fn(&str, Value, Arc<AtomicBool>) -> Reply + Send + Sync;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    tool: String,
    args: Value,
}

fn launch(root: &Path, read_only: bool) -> Result<Child> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("--root").arg(root).arg("daemon");
    if read_only {
        cmd.arg("--read-only");
    }
    cmd.process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("E_IO: starting IPC daemon")
}

fn connection(ep: &Endpoint, read_only: bool, autostart: bool) -> Result<Option<UnixStream>> {
    if let Some(stream) = ep.connect()? {
        return Ok(Some(stream));
    }
    let _guard = ep.launching()?;
    let mut child: Option<Child> = None;
    let end = Instant::now() + BOOT;
    loop {
        if let Some(stream) = ep.connect()? {
            if let Some(mut process) = child {
                thread::spawn(move || {
                    let _ = process.wait();
                });
            }
            return Ok(Some(stream));
        }
        if let Some(process) = &mut child {
            ensure!(
                process.try_wait()?.is_none(),
                "E_IO: IPC daemon exited during startup"
            );
        } else if !ep.occupied()? {
            if !autostart {
                return Ok(None);
            }
            child = Some(launch(&ep.root, read_only)?);
        }
        if Instant::now() >= end {
            if let Some(mut process) = child {
                let _ = process.kill();
                let _ = process.wait();
            }
            anyhow::bail!("E_IO: IPC daemon did not become ready");
        }
        thread::sleep(POLL);
    }
}

pub fn client(root: &Path, read_only: bool, tool: &str, args: Value) -> Result<Reply> {
    let request = frame::encode(&Request {
        tool: tool.into(),
        args,
    })?;
    let ep = Endpoint::new(root, read_only)?;
    let Some(stream) = connection(&ep, read_only, tool != "shutdown")? else {
        return Ok(reply(Ok(json!({"stopped":false,"pid":null}))));
    };
    // Even a partial write can leave the outcome uncertain. Do not reconnect
    // here. A caller may reconcile via its durable request ID and revision.
    frame::send(&stream, &request)?;
    frame::receive(&stream, IDLE)
}

pub fn serve(root: &Path, read_only: bool) -> Result<()> {
    let ep = Endpoint::new(root, read_only)?;
    let hub = crate::hub(&ep.root, read_only)?;
    listen(
        ep.bind()?,
        IDLE,
        Arc::new(move |tool, args, cancel| hub.call(tool, args, cancel)),
    )
}

fn listen(server: Server<'_>, idle: Duration, call: Arc<Handler>) -> Result<()> {
    let state = Arc::new(AtomicU8::new(RUNNING));
    let mut activity = Instant::now();
    let mut workers: Vec<thread::JoinHandle<()>> = Vec::new();
    let result = loop {
        if !workers.is_empty() {
            activity = Instant::now();
            workers.retain(|task| !task.is_finished());
        }
        if state.load(Ordering::Acquire) != RUNNING || activity.elapsed() >= idle {
            break Ok(());
        }
        match server.listener.accept() {
            Ok((stream, _)) => {
                activity = Instant::now();
                if workers.len() == MAX_WORKERS {
                    write_reply(
                        &stream,
                        reply(Err(anyhow::anyhow!("E_LIMIT: IPC connection quota"))),
                    );
                    continue;
                }
                let (dispatch, status) = (call.clone(), state.clone());
                let worker = thread::Builder::new()
                    .name("ronin-ipc".into())
                    .spawn(move || {
                        let response = handle(&stream, &status, &*dispatch)
                            .unwrap_or_else(|error| reply(Err(error)));
                        write_reply(&stream, response);
                    });
                if let Ok(task) = worker {
                    workers.push(task);
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(POLL),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => break Err(e.into()),
        }
    };
    server.unlink();
    state.store(CLOSED, Ordering::Release);
    // Keep the owner lock while an already accepted write finishes.
    for task in workers {
        let _ = task.join();
    }
    result
}

fn write_reply(stream: &UnixStream, response: Reply) {
    let encoded = frame::encode(&response).or_else(|error| frame::encode(&reply(Err(error))));
    if let Ok(bytes) = encoded {
        let _ = frame::send(stream, &bytes);
    }
}

fn handle(stream: &UnixStream, state: &AtomicU8, call: &Handler) -> Result<Reply> {
    let Request { tool, args } = frame::receive(stream, Duration::from_secs(10))?;
    ensure!(
        state.load(Ordering::Acquire) == RUNNING,
        "E_IO: IPC daemon stopping"
    );
    match tool.as_str() {
        "ping" => Ok(reply(Ok(
            json!({"pid":std::process::id(),"idle_seconds":IDLE.as_secs()}),
        ))),
        "shutdown" => {
            let _ = state.compare_exchange(RUNNING, STOPPING, Ordering::AcqRel, Ordering::Acquire);
            while state.load(Ordering::Acquire) != CLOSED {
                thread::sleep(POLL);
            }
            Ok(reply(Ok(json!({"stopped":true,"pid":std::process::id()}))))
        }
        _ => {
            // There is exactly one frame per connection. EOF or additional
            // bytes while Hub runs signal cancellation to its tick loop.
            stream.set_nonblocking(false)?;
            let cancel = Arc::new(AtomicBool::new(false));
            thread::scope(|scope| {
                let flag = cancel.clone();
                thread::Builder::new()
                    .name("ronin-ipc-watch".into())
                    .spawn_scoped(scope, move || {
                        let _ = (&*stream).read(&mut [0]);
                        flag.store(true, Ordering::Release);
                    })?;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    call(&tool, args, cancel)
                }));
                let _ = stream.shutdown(Shutdown::Read);
                result.map_err(|_| anyhow::anyhow!("E_INTERNAL: IPC handler panicked"))
            })
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
