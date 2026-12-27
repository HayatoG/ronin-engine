//! The parent owns the read-locked snapshot and the ordered report. Each
//! subprocess reads that snapshot and writes to an independent working folder.
use anyhow::{Context, Result, ensure};
use clap::Args;
use ronin_agent::author::Journal;
use ronin_testkit::{load, qa};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Args)]
pub struct Test {
    #[arg(long, required_unless_present = "suite")]
    scenario: Option<String>,
    /// Run every scenario or constrain the suite to --scenario
    #[arg(long,value_parser=["regression"])]
    suite: Option<String>,
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long, requires = "suite", default_value_t = 1)]
    seeds: u64,
    #[arg(long, requires = "suite")]
    mutate: bool,
    #[arg(long, requires = "suite", default_value_t = 4)]
    workers: usize,
    #[arg(long, requires = "suite", default_value_t = 2048)]
    memory_mib: u64,
    #[arg(long, requires = "suite", default_value_t = 30000)]
    timeout_ms: u64,
    #[arg(long, requires = "suite")]
    out: Option<PathBuf>,
    #[arg(long)]
    headless: bool,
}
#[derive(Args)]
pub struct Case {
    #[arg(long)]
    scenario: String,
    #[arg(long)]
    seed: u64,
    #[arg(long)]
    mutate: bool,
    #[arg(long)]
    reduce: bool,
}
impl Case {
    pub fn run(self, root: &Path) -> Result<Value> {
        let mut spec = load(root, &self.scenario)?;
        spec.seed = self.seed;
        if !self.reduce {
            return qa::case(root, &spec, self.mutate);
        }
        let mut reduced = qa::reduce(root, &spec, self.mutate, 48)?;
        let inputs: Vec<ronin_core::InputFrame> = serde_json::from_value(reduced["frames"].take())?;
        let mut game = ronin_game::Game::open(root, &spec.fixture, self.seed)?;
        let mut tape = ronin_replay::Replay::new(root, &game)?;
        for frame in &inputs {
            game.step(frame)?;
            tape.push(frame, &game)?;
        }
        let path = Path::new("reduced.replay.json");
        ensure!(!path.try_exists()?, "E_CONFLICT: reduction exists");
        tape.write(path)?;
        ensure!(
            tape.seek(root, inputs.len() as u64, false)?.sim.digest() == game.sim.digest(),
            "E_REPLAY_DIVERGENCE: reduced run"
        );
        reduced.as_object_mut().unwrap().remove("frames");
        reduced["replay"] = json!("reduced.replay.json");
        Ok(reduced)
    }
}

struct Work<'a> {
    source: &'a Path,
    folder: PathBuf,
    scenario: &'a str,
    seed: u64,
    suite: &'a Test,
}
impl Work<'_> {
    fn spawn(&self, attempt: &str) -> Result<Value> {
        let dir = self.folder.join(attempt);
        fs::create_dir(&dir)?;
        let output = dir.join("reply.json");
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.current_dir(&dir)
            .env_clear()
            .env("HOME", dir.canonicalize()?)
            .env("TMPDIR", dir.canonicalize()?)
            .arg("--root")
            .arg(self.source)
            .args([
                "--json",
                "qa-case",
                "--scenario",
                self.scenario,
                "--seed",
                &self.seed.to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(File::create_new(&output)?)
            .stderr(Stdio::null());
        if self.suite.mutate {
            cmd.arg("--mutate");
        }
        if attempt == "reduce" {
            cmd.arg("--reduce");
        }
        let budget = Duration::from_millis(self.suite.timeout_ms);
        let start = Instant::now();
        let mut child = cmd.spawn()?;
        let status = loop {
            if let Some(done) = child.try_wait()? {
                break done;
            }
            if start.elapsed() >= budget {
                let _ = child.kill();
                child.wait()?;
                anyhow::bail!("E_TIMEOUT: scenario exceeded {} ms", self.suite.timeout_ms);
            }
            thread::sleep(Duration::from_millis(3));
        };
        let mut result: Value =
            serde_json::from_slice(&fs::read(&output)?).context("E_WORKER: no valid reply")?;
        if status.success() && result["ok"] == true {
            return Ok(result["result"].take());
        }
        Ok(
            json!({"classification":"failure","scenario":self.scenario,"seed":self.seed,"code":result["code"],"diagnosis":result["diagnostics"]}),
        )
    }
    fn attempt(&self, name: &str) -> Value {
        self.spawn(name).unwrap_or_else(|e|{
            let body=ronin_agent::reply(Err(e)).1;
            json!({"classification":"failure","scenario":self.scenario,"seed":self.seed,"code":body["code"],"diagnosis":body["diagnostics"]})
        })
    }
}

fn folder(root: &Path, out: Option<&Path>) -> Result<PathBuf> {
    if let Some(out) = out {
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(out).context("E_CONFLICT: choose a new output directory")?;
        return Ok(out.into());
    }
    let runs = root.join(".ronin/runs");
    if let Err(e) = fs::create_dir(&runs)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    ensure!(fs::symlink_metadata(&runs)?.is_dir(), "E_PATH: runs");
    Ok(tempfile::Builder::new()
        .prefix("qa-")
        .tempdir_in(runs)?
        .keep())
}
fn weight(dir: &Path) -> Result<u64> {
    let mut total = 0u64;
    for entry in fs::read_dir(dir)? {
        let file = entry?;
        total = total.saturating_add(if file.file_type()?.is_dir() {
            weight(&file.path())?
        } else {
            file.metadata()?.len()
        });
    }
    Ok(total)
}
impl Test {
    pub fn run(self, root: &Path) -> Result<Value> {
        if self.suite.is_none() {
            return ronin_agent::scenario(
                root,
                self.scenario.as_deref().context("E_USAGE: scenario")?,
                self.seed,
            );
        }
        ensure!(
            (1..=10000).contains(&self.seeds)
                && (1..=32).contains(&self.workers)
                && (1..=600000).contains(&self.timeout_ms),
            "E_LIMIT: suite arguments"
        );
        let lock = Journal::open(root)?;
        ronin_agent::scripts::refresh(root, false)?;
        let project = ronin_agent::project::checked(root, &lock)?;
        drop(lock);
        let lock = Journal::open(root)?;
        let source = lock.dir();
        let revision = lock.revision(&ronin_project::load(source)?.revision);
        ensure!(
            project["revision"] == revision,
            "E_REVISION_CONFLICT: project changed"
        );
        let mut ids = vec![];
        if let Some(id) = &self.scenario {
            ids.push(id.clone());
        } else {
            for e in fs::read_dir(source.join("tests"))? {
                let e = e?;
                if e.file_type()?.is_file()
                    && let Some(id) = e.file_name().to_str().and_then(|s| s.strip_suffix(".json"))
                {
                    ids.push(id.to_owned());
                }
            }
        }
        ids.sort();
        ensure!(
            !ids.is_empty() && (ids.len() as u64) * self.seeds <= 10000,
            "E_LIMIT: 1..10000 cases"
        );
        let mut specs = vec![];
        for id in &ids {
            let spec = load(source, id)?;
            let first = self.seed.unwrap_or(spec.seed);
            for i in 0..self.seeds {
                specs.push((id, first.checked_add(i).context("E_INPUT: seed overflow")?));
            }
        }
        // Limit process count using a conservative base and expansion budget.
        // The estimate is not an OS reservation or a per-process RSS guarantee.
        let per_worker = 256 + weight(source)?.div_ceil(1 << 20) * 8;
        let workers = self
            .workers
            .min(usize::try_from(self.memory_mib / per_worker)?)
            .min(specs.len())
            .min(thread::available_parallelism()?.get());
        ensure!(
            workers > 0,
            "E_LIMIT: need at least {per_worker} MiB per worker"
        );
        let out = folder(root, self.out.as_deref())?;
        let jobs: Vec<_> = specs
            .into_iter()
            .enumerate()
            .map(|(i, (id, seed))| Work {
                source,
                folder: out.join(format!("case-{i:05}")),
                scenario: id,
                seed,
                suite: &self,
            })
            .collect();
        for job in &jobs {
            fs::create_dir(&job.folder)?;
        }
        let next = AtomicUsize::new(0);
        let mut rows = vec![Value::Null; jobs.len()];
        thread::scope(|s| -> Result<()> {
            let run = || {
                let mut local = vec![];
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(i) else { break };
                    local.push((i, job.attempt("initial")));
                }
                local
            };
            let handles = (0..workers).map(|_| s.spawn(run)).collect::<Vec<_>>();
            for handle in handles {
                for (i, row) in handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("E_WORKER: launcher panicked"))?
                {
                    rows[i] = row;
                }
            }
            Ok(())
        })?;
        let mut minimized = BTreeSet::new();
        let mut counts = BTreeMap::<String, usize>::new();
        let mut confirmed = 0;
        let mut incidents = vec![];
        let mut failures = 0;
        for (i, (job, row)) in jobs.iter().zip(&mut rows).enumerate() {
            if matches!(
                row["classification"].as_str(),
                Some("failure" | "suspected_block")
            ) {
                let single = job.attempt("single");
                let same = ["classification", "code", "assertion", "revision", "digest"]
                    .iter()
                    .all(|k| row[*k] == single[*k]);
                row["reproduced"] = json!(same);
                if same {
                    confirmed += 1;
                    if row["classification"] == "failure"
                        && row["assertion"].is_string()
                        && minimized.len() < 8
                        && minimized.insert((job.scenario, row["assertion"].clone().to_string()))
                    {
                        row["reduction"] = job.attempt("reduce");
                    }
                } else {
                    row["classification"] = json!("inconclusive");
                    row["retry_code"] = single["code"].clone();
                }
                if incidents.len() < 12 {
                    incidents.push(json!({"index":i,"seed":job.seed,"scenario":job.scenario,"code":row["code"],"classification":row["classification"],"reproduced":same}));
                }
            }
            let class = row["classification"]
                .as_str()
                .context("E_WORKER: classification")?;
            if matches!(class, "failure" | "inconclusive") {
                failures += 1;
            }
            *counts.entry(class.into()).or_default() += 1;
            row["index"] = json!(i);
        }
        let path = out.join("summary.json");
        let summary = json!({"schema_version":1,"ok":failures==0,"code":if failures==0{"OK"}else{"E_REGRESSION"},"revision":revision,"suite":"regression","seeds":self.seeds,"scenarios":ids.len(),"cases":jobs.len(),"mutate":self.mutate,"counts":counts,"reproduced":confirmed,"incidents":incidents,"metrics":{"workers":workers,"timeout_ms":self.timeout_ms,"estimated_mib_per_worker":per_worker,"budget_mib":self.memory_mib}});
        let mut full = summary.clone();
        full["results"] = json!(rows);
        fs::write(&path, serde_json::to_vec_pretty(&full)?)?;
        let mut result = summary;
        result["artifacts"] = json!([path]);
        Ok(result)
    }
}
