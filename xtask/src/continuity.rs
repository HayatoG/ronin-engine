//! Local checkpoint journal. A report is never a command to run.
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::{Component, Path, PathBuf},
    process::Command,
};

mod checks;
#[cfg(test)]
mod tests;

const REPORT: &str = ".ronin/evidence/forge-handoff.json";
const CURSOR: &str = ".ronin/run.json";
const ARCHIVE: &str = ".ronin/evidence/history";
const FIRST_ACTION: &str = "Conferir o consumidor M12 e testar baú e porta por memória e manifesto";
const ORDER: [&str; 32] = [
    "M00", "M01", "M02", "M03", "M04", "M05", "M06", "M07", "M08", "M09", "M10", "M11", "M12",
    "M13", "E00", "E01", "E02", "E03", "E04", "E05", "E06", "E07", "E08", "E09", "E10", "E11",
    "E12", "E13", "E14", "E15", "E16", "E17",
];

#[derive(Parser)]
#[command(name = "cargo xtask ronin")]
struct Cli {
    #[command(subcommand)]
    action: Action,
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum Action {
    /// Print the recovered state without writing any file.
    Status,
    /// Record a verified milestone, followed optionally by an extra Cargo command.
    Checkpoint {
        milestone: String,
        #[arg(long)]
        next: String,
        #[arg(long)]
        blocked: Vec<String>,
        #[arg(last = true)]
        extra: Vec<String>,
    },
    /// Run mandatory checks. Store the result and, optionally, a new copy.
    VerifyHandoff {
        #[arg(long, default_value = REPORT)]
        out: PathBuf,
    },
    /// Advance once, refusing stale source, logs and evidence.
    Advance {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Proof {
    milestone: String,
    input_hash: String,
    command: String,
    evidence: String,
    digest: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct State {
    schema_version: u32,
    revision: u64,
    phase: String,
    milestone: String,
    status: String,
    forge_root: String,
    engine_root: String,
    last_verified: Option<Proof>,
    handoff: Option<Proof>,
    next_action: String,
    blocked_checks: Vec<String>,
}

fn initial() -> State {
    State {
        schema_version: 1,
        revision: 1,
        phase: "forge".into(),
        milestone: "M00".into(),
        status: "in_progress".into(),
        forge_root: ".".into(),
        engine_root: "engine".into(),
        last_verified: None,
        handoff: None,
        next_action: "Retomar a verificação do workspace e do leitor GLB".into(),
        blocked_checks: vec![],
    }
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_reader(
        File::open(path).with_context(|| path.display().to_string())?,
    )?)
}

fn atomic(path: &Path, data: &[u8], replace: bool) -> Result<()> {
    let dir = path.parent().context("no parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    if replace {
        tmp.persist(path)?;
    } else {
        tmp.persist_noclobber(path)?;
    }
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn local(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = Path::new(relative);
    ensure!(
        path.starts_with(".ronin/evidence")
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "bad evidence path"
    );
    let abs = root.join(path).canonicalize()?;
    ensure!(
        abs.starts_with(root.canonicalize()?.join(".ronin/evidence")),
        "external evidence"
    );
    Ok(abs)
}

impl Proof {
    fn report(&self, root: &Path) -> Result<Value> {
        let bytes = fs::read(local(root, &self.evidence)?)?;
        ensure!(digest(&bytes) == self.digest, "report changed");
        let doc: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            doc["ok"] == true
                && doc["milestone"] == self.milestone
                && doc["input_hash"] == self.input_hash
                && doc["command"] == self.command,
            "mismatched report"
        );
        let logs = fs::read(local(root, doc["log"].as_str().context("missing log")?)?)?;
        ensure!(
            doc["log_hash"] == digest(&logs) && !logs.is_empty(),
            "log changed"
        );
        Ok(doc)
    }
}

impl State {
    fn validate(&self, root: &Path) -> Result<()> {
        ensure!(
            self.schema_version == 1
                && self.revision > 0
                && self.forge_root == "."
                && self.engine_root == "engine",
            "unexpected cursor schema"
        );
        let idx = ORDER
            .iter()
            .position(|&x| x == self.milestone)
            .context("invalid milestone")?;
        ensure!(
            self.phase == if idx < 14 { "forge" } else { "engine" },
            "wrong phase"
        );
        let last = self.last_verified.as_ref().map(|p| p.milestone.as_str());
        let completed =
            self.status == "completed" && self.milestone == "E17" && last == Some("E17");
        ensure!(
            completed
                || (self.status == "in_progress"
                    && (last == idx.checked_sub(1).map(|i| ORDER[i])
                        || (idx == 13 && last == Some("M13")))),
            "invalid progression"
        );
        if let Some(proof) = &self.last_verified {
            proof.report(root)?;
        }
        ensure!(idx < 14 || self.handoff.is_some(), "missing handoff");
        Ok(())
    }

    fn checkpoint(&mut self, proof: Proof, next: String, blocked: Vec<String>) -> Result<()> {
        ensure!(
            proof.milestone == self.milestone && self.status == "in_progress",
            "stale checkpoint"
        );
        let idx = ORDER
            .iter()
            .position(|&x| x == self.milestone)
            .context("invalid milestone")?;
        match self.milestone.as_str() {
            "M13" => self.handoff = None,
            "E17" => self.status = "completed".into(),
            _ => self.milestone = ORDER[idx + 1].into(),
        }
        self.last_verified = Some(proof);
        self.next_action = next;
        if !blocked.is_empty() {
            self.blocked_checks = blocked;
        }
        Ok(())
    }

    fn advance(&mut self, root: &Path) -> Result<bool> {
        if self.phase == "engine" {
            return Ok(false);
        }
        ensure!(self.milestone == "M13", "incomplete Forge");
        let proof = self.handoff.as_ref().context("run verify-handoff first")?;
        let doc = proof.report(root)?;
        ensure!(
            proof.milestone == "F1-F6"
                && proof.evidence == REPORT
                && proof.input_hash == checks::inputs(root, false)?,
            "stale transfer"
        );
        ensure!(
            doc["commands"] == json!(checks::transfer())
                && doc["checkpoints"] == json!(checkpoints(root)?),
            "invalid transfer evidence"
        );
        self.phase = "engine".into();
        self.milestone = "E00".into();
        self.next_action = FIRST_ACTION.into();
        Ok(true)
    }
}

// Each successful revision has a separate record. Lost or truncated cursor files
// are reconstructed from the latest valid record, including its original report.
fn history(root: &Path) -> Result<Vec<PathBuf>> {
    let dir = root.join(ARCHIVE);
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut names = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.retain(|p| p.extension().is_some_and(|s| s == "json"));
    names.sort_unstable_by(|a, b| b.cmp(a));
    Ok(names)
}

fn recover(root: &Path) -> Result<State> {
    let mut state = read::<State>(&root.join(CURSOR))
        .ok()
        .filter(|s| s.validate(root).is_ok())
        .unwrap_or_else(initial);
    for path in history(root)? {
        if let Ok(entry) = read::<State>(&path)
            && entry.revision >= state.revision
            && entry.validate(root).is_ok()
        {
            state = entry;
            break;
        }
    }
    Ok(state)
}

fn checkpoints(root: &Path) -> Result<Vec<Proof>> {
    let mut proofs = std::collections::BTreeMap::new();
    for path in history(root)? {
        if let Ok(state) = read::<State>(&path)
            && let Some(proof) = state.last_verified
            && proof.milestone.starts_with('M')
            && !proofs.contains_key(&proof.milestone)
        {
            let report = proof.report(root)?;
            ensure!(
                report["commands"].as_array().is_some_and(|cmds| cmds
                    .starts_with(&checks::base().iter().map(|c| json!(c)).collect::<Vec<_>>())),
                "missing CPU tests"
            );
            proofs.insert(proof.milestone.clone(), proof);
        }
    }
    ORDER[..14]
        .iter()
        .map(|&id| {
            proofs
                .remove(id)
                .with_context(|| format!("missing {id} evidence"))
        })
        .collect()
}

fn save(root: &Path, state: &mut State) -> Result<()> {
    let max = history(root)?
        .iter()
        .filter_map(|p| p.file_stem()?.to_str()?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    state.revision = max
        .max(state.revision)
        .checked_add(1)
        .context("cursor revision overflow")?;
    state.validate(root)?;
    let bytes = serde_json::to_vec_pretty(state)?;
    atomic(
        &root
            .join(ARCHIVE)
            .join(format!("{:020}.json", state.revision)),
        &bytes,
        false,
    )?;
    atomic(&root.join(CURSOR), &bytes, true)
}

fn lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root.join(".ronin"))?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".ronin/run.lock"))?;
    file.lock()?;
    Ok(file)
}

pub fn run(args: &[String]) -> Result<()> {
    let cli = Cli::parse_from(std::iter::once("ronin").chain(args.iter().map(String::as_str)));
    let cwd = std::env::current_dir()?;
    let root = cwd
        .ancestors()
        .find(|p| p.join("xtask/src/continuity.rs").is_file() && p.join("Cargo.toml").is_file())
        .context("missing Forge workspace")?;
    ensure!(cwd == root, "run from the Forge workspace root");
    let _lock = if matches!(cli.action, Action::Status) {
        None
    } else {
        Some(lock(root)?)
    };
    let mut state = recover(root)?;
    match cli.action {
        Action::Status => {}
        Action::Checkpoint {
            milestone,
            next,
            blocked,
            extra,
        } => {
            ensure!(
                state.milestone == milestone && state.status == "in_progress",
                "current milestone is {}",
                state.milestone
            );
            ensure!(!next.trim().is_empty(), "missing next action");
            let mut commands = checks::base();
            if !extra.is_empty() {
                ensure!(
                    matches!(
                        extra[0].as_str(),
                        "test" | "run" | "xtask" | "check" | "build"
                    ),
                    "unsupported command"
                );
                ensure!(
                    !extra.iter().any(|arg| arg == "ronin" || arg == "--config"),
                    "recursive or configured command"
                );
                commands.push(extra);
            }
            if milestone.starts_with('E') {
                let transfer = state.handoff.as_ref().context("missing transfer")?;
                transfer.report(root)?;
                ensure!(
                    transfer.input_hash == checks::inputs(root, false)?,
                    "rerun verify-handoff, Forge changed"
                );
            }
            if milestone == "E17" {
                commands.extend(checks::engine_release());
            }
            let proof = checks::execute(root, &milestone, &commands, &[], &blocked)?;
            state.checkpoint(proof, next, blocked)?;
            save(root, &mut state)?;
        }
        Action::VerifyHandoff { out } => {
            ensure!(
                state.phase == "engine" || state.milestone == "M13",
                "incomplete Forge"
            );
            let proofs = checkpoints(root)?;
            let mut proof = checks::execute(
                root,
                "F1-F6",
                &checks::transfer(),
                &proofs,
                &state.blocked_checks,
            )?;
            let report = fs::read(local(root, &proof.evidence)?)?;
            if out != Path::new(REPORT) {
                atomic(&root.join(out), &report, false)?;
            }
            atomic(&root.join(REPORT), &report, true)?;
            proof.evidence = REPORT.into();
            state.handoff = Some(proof);
            save(root, &mut state)?;
        }
        Action::Advance { from, to } => {
            ensure!(from == "M13" && to == "E00", "only M13 to E00 supported");
            if state.advance(root)? {
                save(root, &mut state)?;
            } else {
                eprintln!("transfer already completed");
            }
        }
    }
    let mut output = serde_json::to_value(&state)?;
    if let Some(handoff) = &state.handoff {
        output["handoff_current"] = json!(
            handoff.report(root).is_ok() && handoff.input_hash == checks::inputs(root, false)?
        );
    }
    println!(
        "{}",
        if cli.json {
            serde_json::to_string(&output)?
        } else {
            serde_json::to_string_pretty(&output)?
        }
    );
    Ok(())
}
