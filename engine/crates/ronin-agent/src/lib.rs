//! Transport-independent CPU operations. A single reply maps to CLI exit
//! status and to the structured result of the session protocol.
pub mod author;
pub mod build;
pub mod catalog;
pub mod hub;
pub mod isolation;
pub mod jobs;
pub mod observe;
pub mod preview;
pub mod profile;
pub mod project;
pub mod replay;
pub mod scripts;
use anyhow::{Context, Result, ensure};
use ronin_core::InputFrame;
use ronin_sim::Simulation;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read, path::Path};

pub const MAX_TICKS: u64 = 1_000_000;
pub const MAX_INPUT_BYTES: u64 = 16 << 20;
pub const SEED: u64 = 48291;

pub fn capabilities() -> Value {
    json!({"name":"ronin","version":env!("CARGO_PKG_VERSION"),"profiles":["sim","capture","desktop"],
        "commands":["capabilities","new","check","inspect","simulate","build","profile","job","test","capture","observe","sheet","diff","play","compile","sandbox","forge","plan","apply","reconcile","undo","redo","mcp","rpc","schema","completions","codex-config","example","preview","record","replay"],"templates":["empty","third-person","courtyard"],"tick_hz":60,"max_ticks":MAX_TICKS,
        "gameplay_sdk":{"current":ronin_project::SDK_MAJOR,"supported":[1,2],"schemas":["sdk.v1","sdk.v2"]},
        "components":ronin_world::registry().as_object().unwrap().keys().collect::<Vec<_>>(),"max_input_bytes":MAX_INPUT_BYTES,"input_ticks":"one_based","headless":true})
}

pub fn component(name: &str) -> Result<Value> {
    let spec = ronin_world::registry()
        .get(name)
        .context("E_COMPONENT: unknown component")?;
    Ok(json!({"name":name,"definition":spec}))
}

pub fn read_frames(input: Option<&Path>, ticks: u64) -> Result<BTreeMap<u64, InputFrame>> {
    let Some(path) = input else {
        return Ok(BTreeMap::new());
    };
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_INPUT_BYTES, "E_LIMIT: input file");
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Action {
        tick: u64,
        frame: InputFrame,
    }
    let mut frames = BTreeMap::new();
    for a in serde_json::from_slice::<Vec<Action>>(&bytes)
        .context("E_INPUT: expected an array of tick and frame objects")?
    {
        ensure!((1..=ticks).contains(&a.tick), "E_INPUT: tick out of range");
        a.frame.validate().context("E_INPUT: invalid input")?;
        ensure!(
            frames.insert(a.tick, a.frame).is_none(),
            "E_INPUT: duplicate tick"
        );
    }
    Ok(frames)
}

pub fn simulate(seed: u64, ticks: u64, input: Option<&Path>) -> Result<Value> {
    ensure!(ticks <= MAX_TICKS, "E_LIMIT: simulation");
    let frames = read_frames(input, ticks)?;
    let mut sim = Simulation::new(seed)?;
    let neutral = InputFrame::default();
    for tick in 1..=ticks {
        sim.step(frames.get(&tick).unwrap_or(&neutral))?;
    }
    Ok(sim.snapshot())
}

pub fn inspect(seed: u64, entity: Option<&str>) -> Result<Value> {
    let state = simulate(seed, 0, None)?;
    let Some(id) = entity else { return Ok(state) };
    let entities = &state["entities"];
    let value = match entities.as_array() {
        Some(list) => list.iter().find(|e| e["id"] == id),
        None => entities.get(id),
    }
    .context("E_ENTITY: unknown entity")?;
    Ok(json!({"tick":state["tick"],"entity":value,"id":id}))
}

pub fn scenario(root: &Path, id: &str, seed: Option<u64>) -> Result<Value> {
    project::check(root)?;
    let mut spec = ronin_testkit::load(root, id)?;
    if let Some(value) = seed {
        spec.seed = value;
    }
    Ok(ronin_testkit::Run::play(root, &spec)?.report)
}

pub fn reply(result: Result<Value>) -> (u8, Value) {
    let mut response = json!({"schema_version":1,"ok":true,"code":"OK","revision":null,
        "changed":[],"diagnostics":[],"artifacts":[],"metrics":{},"unverified":[]});
    let status = match result {
        Ok(value) => {
            response["revision"] = value
                .get("revision")
                .or(value.get("digest"))
                .cloned()
                .unwrap_or_default();
            for field in [
                "metrics",
                "artifacts",
                "unverified",
                "changed",
                "diagnostics",
            ] {
                if let Some(details) = value.get(field) {
                    response[field] = details.clone();
                }
            }
            let pass = value["ok"] != false;
            if !pass {
                response["code"] = value["code"].clone();
                response["ok"] = json!(false);
                response["diagnostics"] =
                    json!([{"code":value["code"],"details":value["measurements"]}]);
            }
            response["result"] = value;
            if pass {
                0
            } else if matches!(
                response["code"].as_str(),
                Some("E_RECONCILE_CONFLICT" | "E_REVISION_CONFLICT")
            ) {
                5
            } else {
                4
            }
        }
        Err(e) => {
            let message = format!("{e:#}");
            let io = e.downcast_ref::<std::io::Error>().is_some();
            let code = message
                .split(|c: char| c.is_whitespace() || c == ':')
                .find(|s| {
                    s.starts_with("E_")
                        && s.chars()
                            .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
                })
                .unwrap_or(if io { "E_IO" } else { "E_VALIDATION" });
            response["ok"] = json!(false);
            response["code"] = json!(code);
            response["diagnostics"] = json!([{"code":code,"message":message}]);
            match code {
                "E_USAGE" | "E_INPUT" | "E_SCHEMA" | "E_BATCH" | "E_CONTRACT" => 2,
                "E_CAPABILITY"
                | "E_NO_RENDER_ADAPTER"
                | "E_VERSION"
                | "E_PROFILE"
                | "E_REPLAY_INCOMPATIBLE"
                | "E_INTEGRITY"
                | "E_INCOMPATIBLE" => 3,
                "E_CONFLICT"
                | "E_STALE_PLAN"
                | "E_REVISION"
                | "E_REVISION_CONFLICT"
                | "E_STALE_SESSION"
                | "E_RECONCILE_CONFLICT"
                | "E_IDEMPOTENCY" => 5,
                "E_CANCELLED" | "E_LIMIT" | "E_IO" | "E_TIMEOUT" => 6,
                "E_INTERNAL" => 7,
                _ => 4,
            }
        }
    };
    (status, response)
}
