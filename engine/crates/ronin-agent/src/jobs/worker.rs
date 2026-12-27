use super::*;
use crate::isolation::{FILES, Snapshot, TOTAL, staged};
use anyhow::{Context, bail, ensure};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    sync::OnceLock,
    time::{Duration, Instant},
};

fn hash_file(path: &Path) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize().to_hex().to_string())
}

fn binary() -> Result<Hash> {
    static BUILD: OnceLock<String> = OnceLock::new();
    if let Some(hash) = BUILD.get() {
        return Ok(Hash(hash.clone()));
    }
    let hash = hash_file(&std::env::current_exe()?)?;
    Ok(Hash(BUILD.get_or_init(|| hash).clone()))
}

pub(super) fn prepare(
    root: &Path,
    scenario: &str,
    seed: Option<u64>,
    timeout_ms: u64,
) -> Result<(Job, Snapshot)> {
    ensure!(
        (1..=120_000).contains(&timeout_ms),
        "E_LIMIT: expected timeout_ms between 1 and 120000"
    );
    let mut stage = Snapshot::new(root, scenario)?;
    let mut spec = ronin_testkit::load(&stage.root, scenario)?;
    let mut project = BTreeMap::new();
    let mut assets = BTreeMap::new();
    for relative in &stage.paths {
        let hash = hash_file(&stage.root.join(relative))?;
        if relative.starts_with("assets/") {
            assets.insert(relative, hash.clone());
        }
        project.insert(relative.as_str(), hash);
    }
    let test = format!("tests/{scenario}.json");
    let scenario_hash = project
        .remove(test.as_str())
        .context("E_JOB: missing scenario")?;
    let hashes = Hashes {
        executable: binary()?,
        scenario: Hash(scenario_hash),
        inputs: Hash(spec.input_hash()?),
        assets: Hash(ronin_core::digest(&assets)?),
        script: Hash(project["scripts/game.json"].clone()),
        project: Hash(ronin_core::digest(&project)?),
    };
    // Preserve the exact original file hash. The only worker-side variation
    // permitted by the contract is the seed in this private copy.
    if let Some(seed) = seed
        && seed != spec.seed
    {
        spec.seed = seed;
        let path = stage.root.join(test);
        let data = serde_json::to_vec(&spec)?;
        stage.bytes = stage.bytes - path.metadata()?.len() + data.len() as u64;
        ensure!(
            stage.bytes <= TOTAL && data.len() <= 2 << 20,
            "E_LIMIT: seeded scenario"
        );
        fs::write(path, data)?;
    }
    let mut job = Job {
        schema_version: 1,
        job_id: Hash(String::new()),
        action: Action::Scenario,
        scenario: spec.id,
        scene: spec.fixture,
        seed: spec.seed,
        platform: Host {
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            engine_version: env!("CARGO_PKG_VERSION").into(),
            backend: "sandbox-exec".into(),
        },
        hashes,
        resources: Limits {
            workers: 1,
            max_ticks: spec.max_ticks,
            max_snapshot_bytes: TOTAL,
            max_files: FILES,
            max_stdout_bytes: 65536,
            network: false,
            gpu: false,
        },
        timeout_ms,
        expected_artifacts: ["job.json", "report.json", "receipt.json"].map(String::from),
    };
    job.job_id = Hash(ronin_core::digest(&job)?);
    Ok((job, stage))
}

pub(super) fn save(dir: &Path, name: &str, value: &Value) -> Result<Value> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    let bytes = serde_json::to_vec(value)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dir.join(name))?;
    Ok(json!({"path":name,"bytes":bytes.len(),"blake3":blake3::hash(&bytes).to_hex().to_string()}))
}

fn error_report(job: &Job, error: &anyhow::Error) -> Value {
    let message = format!("{error:#}");
    let code = match message.split(':').next() {
        Some("E_SANDBOX_TIMEOUT") => "E_TIMEOUT",
        Some("E_SANDBOX_LIMIT") => "E_LIMIT",
        Some(code) if code.starts_with("E_") => code,
        _ => "E_SANDBOX_CHILD",
    };
    json!({"ok":false,"code":code,"seed":job.seed,"scenario":job.scenario,
        "diagnostic":message.chars().take(1024).collect::<String>()})
}

pub(super) fn execute(
    root: &Path,
    request: &Value,
    out: &Path,
    cancel: &AtomicBool,
    spawned: impl FnOnce(u32),
) -> Result<Value> {
    let job = Job::deserialize(request).context("E_CONTRACT: malformed job")?;
    ensure!(job.schema_version == 1, "E_VERSION: unknown job schema");
    let (current, stage) = prepare(root, &job.scenario, Some(job.seed), job.timeout_ms)?;
    ensure!(
        job.platform == current.platform && job.hashes.executable == current.hashes.executable,
        "E_INCOMPATIBLE: job requires the same platform and executable"
    );
    ensure!(
        job == current,
        "E_INTEGRITY: job, limits or project inputs changed"
    );
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(out).context("E_CONFLICT: choose a fresh output directory")?;
    let input = save(out, "job.json", request)?;
    let mut pid = None;
    let start = Instant::now();
    let result = staged(
        &stage,
        &job.scenario,
        Duration::from_millis(job.timeout_ms),
        job.resources.max_stdout_bytes,
        cancel,
        |id| {
            pid = Some(id);
            spawned(id)
        },
    )
    .and_then(|report| {
        ensure!(
            report["scene"] == job.scene
                && report["seed"] == job.seed
                && report["input_hash"] == job.hashes.inputs.0
                && report["final"]["tick"] == job.resources.max_ticks
                && report["assertions"].is_array(),
            "E_SANDBOX_PROTOCOL: worker inputs or length differ"
        );
        Ok(report)
    });
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
    let failed = result.is_err();
    let report = result.unwrap_or_else(|error| error_report(&job, &error));
    let output = save(out, "report.json", &report)?;
    let receipt = json!({"schema_version":1,"job_id":job.job_id,"worker_pid":pid,
        "ok":report["ok"],"code":report["code"],"scenario":job.scenario,"seed":job.seed,
        "timeout_ms":job.timeout_ms,"resources":job.resources,"elapsed_ms":elapsed_ms,
        "artifacts":[input,output]});
    let proof = save(out, "receipt.json", &receipt)?;
    File::open(out)?.sync_all()?;
    if failed {
        bail!(
            "{}: worker stopped, evidence in {}",
            report["code"].as_str().unwrap_or("E_SANDBOX_CHILD"),
            out.display()
        );
    }
    Ok(
        json!({"ok":report["ok"],"code":report["code"],"revision":report["revision"],
        "job_id":job.job_id,"worker_pid":pid,"scenario":job.scenario,"seed":job.seed,
        "assertions":report["assertions"].as_array().map(Vec::len),
        "metrics":{"elapsed_ms":elapsed_ms,"ticks":job.resources.max_ticks},
        "out":out,"artifacts":[input,output,proof]}),
    )
}
