use anyhow::{Context, Result, ensure};
use ronin_replay::{Replay, diagnosis};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Play {
    file: PathBuf,
    /// Global tick (one-based). Zero selects the initial state.
    #[arg(long)]
    seek: Option<u64>,
    /// Select a marker by zero-based index
    #[arg(long, conflicts_with = "seek")]
    marker: Option<usize>,
    /// Include preceding inputs, contacts and game observations
    #[arg(long, conflicts_with = "compare")]
    context: Option<u64>,
    /// Compare against another recording
    #[arg(long,conflicts_with_all=["seek","marker"])]
    compare: Option<PathBuf>,
    #[arg(long,requires_all=["compare","cross_revision"])]
    other_root: Option<PathBuf>,
    /// Allow different project revisions for explicit regression analysis
    #[arg(long)]
    cross_revision: bool,
    /// Keep a pair of shorter replays through the first divergence
    #[arg(long, requires = "compare")]
    reduced: Option<PathBuf>,
    /// InputFrame JSON replacing the selected tick in a new recording
    #[arg(long,requires_all=["seek","out"],conflicts_with_all=["compare","context","cross_revision"])]
    branch: Option<PathBuf>,
    #[arg(long, requires = "branch")]
    out: Option<PathBuf>,
}
impl Play {
    pub fn run(self, root: &Path) -> Result<Value> {
        let tape = Replay::read(&self.file)?;
        if let Some(path) = self.compare {
            return ronin_agent::replay::compare(
                root,
                &tape,
                self.other_root.as_deref().unwrap_or(root),
                &Replay::read(&path)?,
                self.cross_revision,
                self.reduced.as_deref(),
            );
        }
        if let Some(path) = self.branch {
            let out = self.out.context("E_USAGE: branch output")?;
            ensure!(!out.try_exists()?, "E_CONFLICT: choose a fresh branch path");
            let input = serde_json::from_value(ronin_agent::author::read(&path)?)
                .context("E_INPUT: InputFrame")?;
            let edit = diagnosis::branch(
                root,
                &tape,
                self.seek.context("E_USAGE: branch tick")?,
                &input,
            )?;
            edit.write(&out)?;
            return Ok(
                json!({"branch_tick":self.seek,"artifacts":[out],"ticks":edit.inputs.len()}),
            );
        }
        let tick = if let Some(n) = self.marker {
            Some(
                tape.markers
                    .get(n)
                    .and_then(|m| m["tick"].as_u64())
                    .context("E_INPUT: unknown marker")?,
            )
        } else {
            self.seek
        };
        ronin_agent::replay::inspect(root, &tape, tick, self.context, self.cross_revision)
    }
}
