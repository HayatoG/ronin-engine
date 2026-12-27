//! The owner thread is the only place where VMs and mutable worlds live.
//! Both persistent transports use this bounded, sequential mailbox.
mod session;
mod tapes;
use crate::{catalog, reply};
use anyhow::{Context, Result, bail, ensure};
use ronin_authoring::{Mode, journal::Journal};
use ronin_game::Game;
use serde_json::{Value, json};
use session::Session;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub type Capture = fn(&Game, &Path, &Value) -> Result<Value>;
type Reply = (u8, Value);
type Signal = Arc<AtomicBool>;
pub fn ttl() -> Duration {
    Duration::from_millis(
        std::env::var("RONIN_SESSION_TTL_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(300000)
            .clamp(100, 3600000),
    )
}
fn check(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "E_CANCELLED: request");
    Ok(())
}
struct Request {
    tool: String,
    args: Value,
    cancel: Signal,
    answer: mpsc::Sender<Reply>,
}
#[derive(Clone)]
pub struct Hub {
    sender: mpsc::SyncSender<Request>,
    read_only: bool,
}
impl Hub {
    pub fn new(root: &Path, read_only: bool, capture: Capture) -> Result<Self> {
        let root = root.canonicalize()?;
        ensure!(root.is_dir(), "E_PATH: expected project directory");
        let (sender, receiver) = mpsc::sync_channel::<Request>(16);
        std::thread::Builder::new()
            .name("ronin-session".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let mut host = Host {
                    root,
                    read_only,
                    capture,
                    worlds: BTreeMap::new(),
                    receipts: BTreeMap::new(),
                };
                let timeout = ttl();
                loop {
                    let req = receiver.recv_timeout(timeout.min(Duration::from_secs(5)));
                    host.worlds.retain(|_, w| w.last.elapsed() < timeout);
                    let req = match req {
                        Ok(v) => v,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => break,
                    };
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host.run(&req)));
                    let body = match result {
                        Ok(v) => reply(v),
                        Err(_) => {
                            host.worlds.clear();
                            reply(Err(anyhow::anyhow!("E_INTERNAL: isolated session failed")))
                        }
                    };
                    let _ = req.answer.send(
                        if serde_json::to_vec(&body.1).is_ok_and(|b| b.len() <= 65536) {
                            body
                        } else {
                            reply(Err(anyhow::anyhow!(
                                "E_LIMIT: reply over 64 KiB, narrow your query"
                            )))
                        },
                    );
                }
            })?;
        Ok(Self { sender, read_only })
    }
    pub fn tools(&self) -> Vec<Value> {
        catalog::tools(self.read_only)
    }
    pub fn call(&self, tool: &str, args: Value, cancel: Signal) -> Reply {
        if tool.len() > 128 || serde_json::to_vec(&args).map_or(true, |b| b.len() > 4 << 20) {
            return reply(Err(anyhow::anyhow!("E_LIMIT: request")));
        }
        let (answer, rx) = mpsc::channel();
        if self
            .sender
            .try_send(Request {
                tool: tool.into(),
                args,
                cancel: cancel.clone(),
                answer,
            })
            .is_err()
        {
            return reply(Err(anyhow::anyhow!("E_LIMIT: queue full")));
        }
        rx.recv_timeout(Duration::from_secs(90))
            .unwrap_or_else(|_| {
                cancel.store(true, Ordering::Relaxed);
                reply(Err(anyhow::anyhow!(
                    "E_TIMEOUT: inspect the request receipt"
                )))
            })
    }
}
struct Host {
    root: PathBuf,
    read_only: bool,
    capture: Capture,
    worlds: BTreeMap<String, Session>,
    receipts: BTreeMap<String, (String, Value, Instant)>,
}
fn text<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str()
        .with_context(|| format!("E_CONTRACT: missing {k}"))
}
fn project(a: &Value, p: &str) -> Result<()> {
    ensure!(
        a["project_id"].is_null() || a["project_id"] == p,
        "E_PROJECT: wrong project"
    );
    Ok(())
}
fn revision(a: &Value, r: &str) -> Result<()> {
    ensure!(
        a["expected_revision"] == r,
        "E_REVISION_CONFLICT: expected {}, current {r}",
        a["expected_revision"]
    );
    Ok(())
}
impl Host {
    fn run(&mut self, req: &Request) -> Result<Value> {
        let name = req.tool.as_str();
        let a = &req.args;
        check(&req.cancel)?;
        catalog::validate(name, a, self.read_only)?;
        match name {
            "ronin_help" => return catalog::schema(text(a, "name")?),
            "ronin_capabilities" => return Ok(catalog::capabilities(self.read_only)),
            _ => {}
        }
        let id = text(a, "request_id")?;
        let fingerprint = ronin_core::digest(&(name, a))?;
        let cache = matches!(
            name,
            "ronin_session" | "ronin_input" | "ronin_step" | "ronin_capture" | "ronin_build"
        ) || name == "ronin_project" && a["action"] == "create"
            || name == "ronin_replay" && matches!(a["action"].as_str(), Some("export" | "mark"));
        if let Some((old, v, _)) = self.receipts.get(id) {
            ensure!(*old == fingerprint, "E_IDEMPOTENCY: changed request body");
            return Ok(v.clone());
        }
        let mut result = self.dispatch(name, a, &req.cancel)?;
        result["request_id"] = json!(id);
        if cache {
            if self.receipts.len() >= 512
                && let Some(old) = self
                    .receipts
                    .iter()
                    .min_by_key(|(_, r)| r.2)
                    .map(|(k, _)| k.clone())
            {
                self.receipts.remove(&old);
            }
            self.receipts
                .insert(id.to_owned(), (fingerprint, result.clone(), Instant::now()));
        }
        Ok(result)
    }
    fn dispatch(&mut self, name: &str, a: &Value, cancel: &AtomicBool) -> Result<Value> {
        let root = &self.root;
        let action = a["action"].as_str();
        match name {
            "ronin_project" if action == Some("create") => {
                let key = text(a, "name")?;
                ensure!(
                    catalog::safe(key) && !root.join("ronin.toml").exists(),
                    "E_PATH: use a new project name in an empty workspace"
                );
                crate::project::create(&root.join(key), a["template"].as_str().unwrap_or("empty"))
            }
            "ronin_project" | "ronin_check" | "ronin_test" => {
                ensure!(
                    action.is_none_or(|op| op == "open"),
                    "E_CONTRACT: open or create"
                );
                let lock = Journal::open(root)?;
                let p = ronin_project::load(root)?;
                project(a, &p.id)?;
                let rev = lock.revision(&p.revision);
                if name == "ronin_check" {
                    return crate::project::checked(root, &lock);
                }
                if name == "ronin_project" {
                    return Ok(
                        json!({"project_id":p.id,"revision":rev,"scene":p.scene,"seed":p.seed}),
                    );
                }
                let mut s = ronin_testkit::load(root, text(a, "scenario")?)?;
                if let Some(seed) = a["seed"].as_u64() {
                    s.seed = seed;
                }
                let mut report = ronin_testkit::Run::play(root, &s)?.report;
                report["scene_revision"] = report["revision"].take();
                report["revision"] = json!(rev);
                Ok(report)
            }
            "ronin_build" => {
                let id = text(a, "request_id")?;
                let mut result = crate::build::package(
                    root,
                    &root.join("dist").join(id),
                    a["game_version"].as_str().unwrap_or("1.0.0"),
                    Some((text(a, "project_id")?, text(a, "expected_revision")?)),
                    || check(cancel),
                )?;
                result["artifacts"] = json!([format!("dist/{id}/manifest.json")]);
                Ok(result)
            }
            "ronin_profile" => {
                let lock = Journal::open(root)?;
                let p = ronin_project::load_runtime(root)?;
                project(a, &p.id)?;
                let times = a["repetitions"].as_u64().unwrap_or(20);
                ensure!((1..=20).contains(&times), "E_LIMIT: 1..20 iterations");
                let mut value = crate::profile::headless_with(
                    lock.dir(),
                    text(a, "scenario")?,
                    times as usize,
                    || check(cancel),
                )?;
                value["project_revision"] = value["revision"].take();
                value["revision"] = json!(lock.revision(&p.revision));
                Ok(value)
            }
            "ronin_replay" => self.tapes(a),
            "ronin_query" => {
                let mut view =
                    crate::project::inspect(root, a["scene"].as_str(), a["entity"].as_str())?;
                project(a, text(&view, "project_id")?)?;
                if let Some(map) = view["entities"].as_object_mut() {
                    let prefix = a["prefix"].as_str().unwrap_or("");
                    map.retain(|id, v| {
                        id.starts_with(prefix)
                            && (a["asset_id"].is_null() || a["asset_id"] == v["asset"])
                    });
                    crate::observe::page(
                        &mut view,
                        "entities",
                        a["offset"].as_u64().unwrap_or_default(),
                        a["limit"].as_u64().unwrap_or(20),
                    )?;
                }
                Ok(view)
            }
            "ronin_forge" if action.is_none_or(|x| x == "inspect") => {
                let mut report = crate::author::inspect(root, text(a, "asset_id")?)?;
                project(a, text(&report, "project_id")?)?;
                if a["recipe"] != true {
                    report.as_object_mut().unwrap().remove("recipe");
                }
                crate::observe::page(
                    &mut report,
                    "nodes",
                    a["offset"].as_u64().unwrap_or_default(),
                    a["limit"].as_u64().unwrap_or(20),
                )?;
                Ok(report)
            }
            "ronin_plan" | "ronin_apply" | "ronin_forge" => {
                let mode = match (name, action) {
                    ("ronin_plan", _) | ("ronin_forge", Some("plan")) => Mode::Plan,
                    ("ronin_apply", None | Some("apply")) | ("ronin_forge", Some("apply")) => {
                        Mode::Apply
                    }
                    ("ronin_apply", Some("undo")) => Mode::Undo,
                    ("ronin_apply", Some("redo")) => Mode::Redo,
                    _ => bail!("E_CONTRACT: invalid edit action"),
                };
                let mut body = a.clone();
                body.as_object_mut()
                    .unwrap()
                    .retain(|k, _| k != "action" && k != "limit");
                let batch = crate::author::parse(body, name == "ronin_forge")?;
                let mut w = batch
                    .session_id
                    .as_ref()
                    .map(|id| {
                        self.worlds
                            .get_mut(id)
                            .context("E_SESSION: unknown session")
                    })
                    .transpose()?;
                check(cancel)?;
                let result = ronin_authoring::execute_with(
                    root,
                    mode,
                    &batch,
                    w.as_deref_mut().map(|w| &mut w.game),
                    |_| check(cancel),
                )?;
                if let Some(session) = w
                    && mode != Mode::Plan
                    && session.revision == batch.expected_revision
                {
                    session.revision = text(&result, "revision")?.to_owned();
                    session.last = Instant::now();
                    session.recording = if session.game.tick() == 0 {
                        ronin_replay::Replay::new(root, &session.game).ok()
                    } else {
                        None
                    };
                }
                Ok(result)
            }
            _ => self.session(name, a, cancel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quota_cancel_and_read_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let hub = Hub::new(root.path(), true, |_, _, _| unreachable!())?;
        assert!(
            !hub.tools()
                .iter()
                .any(|v| v["name"] == "ronin_apply" || v["name"] == "ronin_build")
        );
        let request =
            |name: &str, v: Value, flag| hub.call(name, v, Arc::new(AtomicBool::new(flag))).1;
        assert_eq!(
            request("ronin_query", json!({}), true)["code"],
            "E_CANCELLED"
        );
        assert_eq!(
            request("ronin_forge", json!({"action":"apply"}), false)["code"],
            "E_CAPABILITY"
        );
        assert_eq!(
            request("ronin_project", json!({"action":"create"}), false)["code"],
            "E_CAPABILITY"
        );
        assert_eq!(
            request(
                "ronin_capabilities",
                json!({"request_id":"../escape"}),
                false
            )["code"],
            "E_CONTRACT"
        );
        assert_eq!(
            request("ronin_capabilities", json!({"k":"A".repeat(4<<20)}), false)["code"],
            "E_LIMIT"
        );
        let caps = request("ronin_capabilities", json!({}), false);
        assert_eq!(caps["result"]["read_only"], true);
        Ok(())
    }
}
