//! Host acceptance on the trusted courtyard example. Only this proof runs a
//! known scenario in-process for comparison. Normal jobs never do so.
use super::*;
use anyhow::{Context, ensure};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::{atomic::Ordering, mpsc},
    thread,
    time::Duration,
};

fn directory(root: &Path) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for component in [".ronin", "runs"] {
        path.push(component);
        match fs::create_dir(&path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                ensure!(
                    fs::symlink_metadata(&path)?.is_dir(),
                    "E_PATH: invalid runs directory"
                );
            }
            other => other?,
        }
    }
    Ok(tempfile::Builder::new()
        .prefix("r18-")
        .tempdir_in(path)?
        .keep())
}

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// Read every artifact back from disk. Receipt hashes refer to actual bytes,
/// so a later worker cannot silently replace a predecessor's report.
fn evidence(dir: &Path, job: &Value, code: &str) -> Result<BTreeMap<String, String>> {
    let receipt = read(&dir.join("receipt.json"))?;
    let report = read(&dir.join("report.json"))?;
    ensure!(
        read(&dir.join("job.json"))? == *job
            && receipt["job_id"] == job["job_id"]
            && receipt["worker_pid"].as_u64().is_some_and(|pid| pid > 1)
            && receipt["seed"] == job["seed"]
            && report["seed"] == job["seed"]
            && receipt["resources"] == job["resources"]
            && receipt["timeout_ms"] == job["timeout_ms"]
            && receipt["code"] == code
            && report["code"] == code,
        "E_JOB_PROOF: invalid receipt for {code}"
    );
    let mut hashes = BTreeMap::new();
    for (i, name) in ["job.json", "report.json", "receipt.json"]
        .iter()
        .enumerate()
    {
        let data = fs::read(dir.join(name))?;
        let hash = blake3::hash(&data).to_hex().to_string();
        if i < 2 {
            let item = &receipt["artifacts"][i];
            ensure!(
                item["path"] == *name && item["bytes"] == data.len() && item["blake3"] == hash,
                "E_JOB_PROOF: broken evidence for {code}/{name}"
            );
        }
        hashes.insert((*name).to_owned(), hash);
    }
    Ok(hashes)
}

fn two_workers(root: &Path, dir: &Path, positive: &Value, negative: &Value) -> Result<()> {
    let stop = AtomicBool::new(false);
    let (send, receive) = mpsc::channel();
    thread::scope(|scope| -> Result<()> {
        let a = send.clone();
        let b = send;
        let success = scope.spawn(|| {
            worker::execute(
                root,
                positive,
                &dir.join("parallel"),
                &AtomicBool::new(false),
                move |pid| {
                    let _ = a.send(pid);
                },
            )
        });
        let interrupted = scope.spawn(|| {
            worker::execute(root, negative, &dir.join("cancelled"), &stop, move |pid| {
                let _ = b.send(pid);
            })
        });
        // Both callbacks fire only after a real OS child exists. Cancel just
        // the second worker, then wait for its pipe reader and process cleanup.
        let started = receive.recv_timeout(Duration::from_secs(10));
        let other = receive.recv_timeout(Duration::from_secs(10));
        stop.store(true, Ordering::Release);
        let a = success
            .join()
            .map_err(|_| anyhow::anyhow!("E_JOB_PROOF: worker panicked"))??;
        let b = interrupted
            .join()
            .map_err(|_| anyhow::anyhow!("E_JOB_PROOF: worker panicked"))?;
        ensure!(
            started? != other?
                && a["ok"] == true
                && b.is_err_and(|e| e.to_string().starts_with("E_CANCELLED:")),
            "E_JOB_PROOF: cancellation did not stay local"
        );
        Ok(())
    })
}

/// R18. Keep the five independent output directories under a unique run ID
/// so a later invocation never cleans up or mutates prior evidence.
pub fn verify(root: &Path) -> Result<Value> {
    let scenario = "complete_run";
    let seed = 91_071;
    let primary = create(root, scenario, Some(seed), 15_000)?;
    let mut spec = ronin_testkit::load(root, scenario)?;
    ensure!(
        spec.fixture == "courtyard",
        "E_FIXTURE: job proof needs the courtyard example"
    );
    spec.seed = seed;
    let reference = ronin_testkit::Run::play(root, &spec)?.report;
    ensure!(reference["ok"] == true, "E_JOB_PROOF: invalid baseline");
    let out = directory(root)?;
    worker::save(&out, "reference.json", &reference)?;
    let good = out.join("success");
    let go = AtomicBool::new(false);
    let output = run(root, &primary, &good, &go)?;
    let first = evidence(&good, &primary, "OK")?;
    let mut actual = read(&good.join("report.json"))?;
    let policy = actual
        .as_object_mut()
        .context("E_JOB_PROOF")?
        .remove("isolation")
        .context("E_JOB_PROOF: missing process boundary")?;
    ensure!(
        policy["network"] == false
            && policy["read_only"] == true
            && output["ok"] == true
            && actual["assertions"] == reference["assertions"]
            && actual["input_hash"] == reference["input_hash"]
            && actual["final"] == reference["final"]
            && actual["revision"] == reference["revision"],
        "E_JOB_PROOF: worker diverged"
    );
    let other = create(root, scenario, Some(seed + 1), 15_000)?;
    let cancelled = create(root, scenario, Some(seed + 2), 15_000)?;
    two_workers(root, &out, &other, &cancelled)?;
    evidence(&out.join("parallel"), &other, "OK")?;
    evidence(&out.join("cancelled"), &cancelled, "E_CANCELLED")?;
    let short = create(root, scenario, Some(seed + 3), 1)?;
    let timeout = run(root, &short, &out.join("timeout"), &go);
    ensure!(
        timeout.is_err_and(|e| e.to_string().starts_with("E_TIMEOUT:")),
        "E_JOB_PROOF: deadline not enforced"
    );
    evidence(&out.join("timeout"), &short, "E_TIMEOUT")?;

    // Deliberately contradict a known success in a separate temporary copy.
    let fixture = crate::isolation::Snapshot::new(root, scenario)?;
    spec.assertions.push(ronin_testkit::Assertion::FlagAtEnd {
        name: "victory".into(),
        equals: false,
    });
    fs::write(
        fixture.root.join("tests/complete_run.json"),
        serde_json::to_vec(&spec)?,
    )?;
    let negative = create(&fixture.root, scenario, Some(seed + 4), 15_000)?;
    let failure = run(&fixture.root, &negative, &out.join("failed"), &go)?;
    ensure!(
        failure["ok"] == false && failure["code"] == "E_ASSERTION",
        "E_JOB_PROOF: expected assertion failure"
    );
    evidence(&out.join("failed"), &negative, "E_ASSERTION")?;
    ensure!(
        run(root, &other, &good, &go).is_err() && first == evidence(&good, &primary, "OK")?,
        "E_JOB_PROOF: prior artifacts changed"
    );
    evidence(&out.join("parallel"), &other, "OK")?;
    let mut artifacts = vec!["reference.json".to_owned()];
    for dir in ["success", "parallel", "cancelled", "timeout", "failed"] {
        for file in ["job.json", "report.json", "receipt.json"] {
            artifacts.push(format!("{dir}/{file}"));
        }
    }
    Ok(
        json!({"ok":true,"code":"OK","out":out,"artifacts":artifacts,"equivalent":true,
        "assertions":output["assertions"],"seed":seed,"input_hash":actual["input_hash"],
        "revision":actual["revision"],"policy":policy,"success_hashes":first,
        "outcomes":{"success":"OK","parallel":"OK","cancelled":"E_CANCELLED","timeout":"E_TIMEOUT","failed":"E_ASSERTION"}}),
    )
}
