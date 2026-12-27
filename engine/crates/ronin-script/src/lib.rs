//! Synchronous gameplay VM. The only application input is JSON, including
//! the engine's tick and seeded RNG data. There is no host binding or module
//! loader. Use OS-level process isolation as well for unfamiliar projects.
mod diagnostic;
use anyhow::{Context as _, Result, ensure};
use rquickjs::{
    Context, Function, Persistent, Runtime,
    context::{EvalOptions, intrinsic},
};
use serde_json::{Value, json};
use sourcemap::SourceMap;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const BUNDLE_BYTES: usize = 512 * 1024;
const MAP_BYTES: usize = 2 * 1024 * 1024;
const HEAP: usize = 8 * 1024 * 1024;
const STACK: usize = 256 * 1024;
const INPUT: usize = 128 * 1024;
const OUTPUT: usize = 64 * 1024;
const DEPTH: usize = 24;
const QUEUE: usize = 1024;
const COMMANDS: usize = 128;
const LOAD: Duration = Duration::from_millis(100);
const CALL: Duration = Duration::from_millis(25);

// A preempted worker consumes no VM budget. Keep a separate wall deadline
// so a suspended worker cannot resume with an unlimited budget.
#[derive(Clone, Copy)]
struct Deadline {
    wall: Instant,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    cpu: Duration,
}
impl Deadline {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn thread_cpu() -> Duration {
        use rustix::time::{ClockId, clock_gettime};
        let t = clock_gettime(ClockId::ThreadCPUTime);
        Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
    }
    const HAS_CPU: bool = cfg!(any(target_os = "macos", target_os = "linux"));
    fn new(limit: Duration) -> Self {
        Self {
            wall: Instant::now() + limit * if Self::HAS_CPU { 10 } else { 1 },
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            cpu: Self::thread_cpu() + limit,
        }
    }
    fn expired(self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if Self::thread_cpu() >= self.cpu {
            return true;
        }
        Instant::now() >= self.wall
    }
}
struct Request(Vec<u8>);
impl io::Write for Request {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > INPUT - self.0.len() {
            return Err(io::Error::other("E_SCRIPT_LIMIT: request bytes"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn check(value: &Value, depth: usize, budget: &mut usize) -> Result<()> {
    ensure!(depth <= DEPTH, "E_SCRIPT_LIMIT: JSON depth");
    *budget = budget
        .checked_sub(1)
        .context("E_SCRIPT_LIMIT: request elements")?;
    match value {
        Value::Object(fields) => {
            ensure!(fields.len() <= QUEUE, "E_SCRIPT_LIMIT: object fields");
            for (key, v) in fields {
                *budget = budget
                    .checked_sub(key.len())
                    .context("E_SCRIPT_LIMIT: JSON keys")?;
                check(v, depth + 1, budget)?;
            }
        }
        Value::Array(list) => {
            ensure!(list.len() <= QUEUE, "E_SCRIPT_LIMIT: queue length");
            for v in list {
                check(v, depth + 1, budget)?;
            }
        }
        Value::String(s) => {
            *budget = budget
                .checked_sub(s.len())
                .context("E_SCRIPT_LIMIT: JSON strings")?
        }
        _ => {}
    }
    Ok(())
}

// Persistent handles must drop before their owning context and runtime.
struct Realm {
    invoke: Persistent<Function<'static>>,
    context: Context,
    asynchronous: Arc<AtomicBool>,
}

fn arm(runtime: &Runtime, deadline: Deadline, asynchronous: &Arc<AtomicBool>) {
    let pending = asynchronous.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        pending.load(Ordering::Relaxed) || deadline.expired()
    })));
}

fn complete<T>(
    runtime: &Runtime,
    asynchronous: &AtomicBool,
    deadline: Deadline,
    result: Result<T>,
) -> Result<T> {
    ensure!(
        !asynchronous.load(Ordering::Relaxed) && !runtime.is_job_pending(),
        "E_SCRIPT_ASYNC: promises and dynamic imports are not supported"
    );
    ensure!(
        !deadline.expired(),
        "E_SCRIPT_TIMEOUT: execution deadline exceeded"
    );
    result
}

impl Realm {
    fn new(js: &str, map: Option<&SourceMap>, deadline: Deadline) -> Result<Self> {
        let runtime = Runtime::new()?;
        runtime.set_memory_limit(HEAP);
        runtime.set_max_stack_size(STACK);
        runtime.set_gc_threshold(HEAP / 2);
        let asynchronous = Arc::new(AtomicBool::new(false));
        let pending = asynchronous.clone();
        // Keep the intrinsic so syntax such as async functions and import()
        // can be rejected reliably, even when its result is not returned.
        runtime.set_promise_hook(Some(Box::new(move |_, _, _, _| {
            pending.store(true, Ordering::Relaxed)
        })));
        arm(&runtime, deadline, &asynchronous);
        let context = Context::custom::<(
            intrinsic::Eval,
            intrinsic::Json,
            intrinsic::MapSet,
            intrinsic::Promise,
            intrinsic::TypedArrays,
            intrinsic::RegExpCompiler,
            intrinsic::RegExp,
        )>(&runtime)?;
        let loaded = context.with(|ctx| {
            let run = || -> rquickjs::Result<Persistent<Function<'static>>> {
                let install: Function = ctx.eval(include_str!("bridge.js"))?;
                let mut opts = EvalOptions::default();
                opts.filename = Some(diagnostic::BUNDLE.to_owned());
                ctx.eval_with_options::<(), _>(js, opts)?;
                let handler: rquickjs::Value = ctx.eval(
                    "typeof Ronin === 'undefined' || Ronin === null ? undefined : Ronin.default",
                )?;
                let invoke: Function = install.call((handler, DEPTH, QUEUE, COMMANDS, OUTPUT))?;
                Ok(Persistent::save(&ctx, invoke))
            };
            run().map_err(|e| diagnostic::js_error(&ctx, e, map))
        });
        let invoke = complete(&runtime, &asynchronous, deadline, loaded)?;
        Ok(Self {
            invoke,
            context,
            asynchronous,
        })
    }

    fn run(
        &self,
        input: Vec<u8>,
        map: Option<&SourceMap>,
        deadline: Deadline,
    ) -> Result<(Value, usize)> {
        let runtime = self.context.runtime();
        arm(runtime, deadline, &self.asynchronous);
        let result = self.context.with(|ctx| {
            let run = || -> rquickjs::Result<rquickjs::CString<'_>> {
                let arg = ctx.json_parse(input)?;
                let handler = self.invoke.clone().restore(&ctx)?;
                let response: rquickjs::String = handler.call((arg,))?;
                response.to_cstring()
            };
            let data = run().map_err(|e| diagnostic::js_error(&ctx, e, map))?;
            ensure!(data.len() <= OUTPUT, "E_SCRIPT_LIMIT: UTF-8 response bytes");
            let response: Value = serde_json::from_slice(data.as_bytes())
                .context("E_SCRIPT_RESPONSE: invalid JSON")?;
            let commands = response["commands"]
                .as_array()
                .context("E_SCRIPT_RESPONSE: expected commands")?;
            ensure!(commands.len() <= COMMANDS, "E_SCRIPT_LIMIT: command count");
            Ok((response, data.len()))
        });
        complete(runtime, &self.asynchronous, deadline, result)
    }
}

#[derive(Default)]
struct Stats {
    calls: u64,
    failures: u64,
    reloads: u64,
    commands: u64,
    request_bytes: u64,
    response_bytes: u64,
    load: Duration,
    elapsed: Duration,
    last: Duration,
    max: Duration,
}

/// One active script revision. Its compiled entry point is reused on success.
/// A failing realm is discarded with all JS locals, queued jobs and globals.
/// Only the caller can publish a successfully validated command batch.
pub struct Vm {
    source: String,
    map: Option<SourceMap>,
    map_bytes: usize,
    realm: Option<Realm>,
    stats: Stats,
}

impl Vm {
    pub fn new(js: &str, source_map: &str) -> Result<Self> {
        let start = Instant::now();
        ensure!(
            js.len() <= BUNDLE_BYTES && source_map.len() <= MAP_BYTES,
            "E_SCRIPT_LIMIT: script or source map bytes"
        );
        let map = diagnostic::parse_map(source_map)?;
        let realm = Realm::new(js, map.as_ref(), Deadline::new(LOAD))?;
        Ok(Self {
            source: js.into(),
            map,
            map_bytes: source_map.len(),
            realm: Some(realm),
            stats: Stats {
                load: start.elapsed(),
                ..Default::default()
            },
        })
    }

    pub fn call(&mut self, request: &Value) -> Result<Value> {
        let start = Instant::now();
        let result = self.execute(request);
        let s = &mut self.stats;
        s.calls += 1;
        s.last = start.elapsed();
        s.max = s.max.max(s.last);
        s.elapsed += s.last;
        if result.is_err() {
            s.failures += 1;
            self.realm = None;
        }
        result
    }

    fn execute(&mut self, request: &Value) -> Result<Value> {
        if self.realm.is_none() {
            let start = Instant::now();
            self.realm = Some(Realm::new(
                &self.source,
                self.map.as_ref(),
                Deadline::new(LOAD),
            )?);
            self.stats.reloads += 1;
            self.stats.load += start.elapsed();
        }
        let deadline = Deadline::new(CALL);
        let mut budget = INPUT;
        check(request, 0, &mut budget)?;
        let mut bytes = Request(vec![]);
        serde_json::to_writer(&mut bytes, request)?;
        self.stats.request_bytes += bytes.0.len() as u64;
        let realm = self.realm.as_ref().unwrap();
        let (out, size) = realm.run(bytes.0, self.map.as_ref(), deadline)?;
        self.stats.response_bytes += size as u64;
        self.stats.commands += out["commands"].as_array().unwrap().len() as u64;
        Ok(out)
    }

    pub fn metrics(&self) -> Value {
        let s = &self.stats;
        let heap = self
            .realm
            .as_ref()
            .map(|r| r.context.runtime().memory_usage().malloc_size);
        json!({
            "engine":"QuickJS","bundle_bytes":self.source.len(),"source_map_bytes":self.map_bytes,
            "heap_bytes":heap,"calls":s.calls,"failures":s.failures,"reloads":s.reloads,"commands":s.commands,
            "request_bytes":s.request_bytes,"response_bytes":s.response_bytes,
            "load_us":s.load.as_micros(),"call_us":s.elapsed.as_micros(),"max_call_us":s.max.as_micros(),
            "last_call_us":s.last.as_micros(),
            "limits":{"heap_bytes":HEAP,"stack_bytes":STACK,"depth":DEPTH,"commands":COMMANDS,"queue":QUEUE,
                "bundle_bytes":BUNDLE_BYTES,"source_map_bytes":MAP_BYTES,"request_bytes":INPUT,"response_bytes":OUTPUT,
                "load_ms":LOAD.as_millis(),"call_ms":CALL.as_millis(),"clock":if Deadline::HAS_CPU {"thread_cpu"} else {"wall"},"wall_factor":if Deadline::HAS_CPU {10}else{1}}
        })
    }
}
#[cfg(test)]
mod tests;
