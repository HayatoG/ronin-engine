use super::*;
use ronin_replay::Replay;
use std::fs;

impl Host {
    pub(super) fn tapes(&mut self, a: &Value) -> Result<Value> {
        let action = text(a, "action")?;
        let lock = Journal::open(&self.root)?;
        let p = ronin_project::load(&self.root)?;
        project(a, &p.id)?;
        let dir = self.root.join(".ronin/runs");
        if action == "export" && !dir.try_exists()? {
            fs::create_dir(&dir)?;
        }
        let path = |field: &str| -> Result<PathBuf> {
            let id = text(a, field)?;
            ensure!(
                catalog::safe(id) && fs::symlink_metadata(&dir)?.is_dir(),
                "E_PATH: invalid recording"
            );
            let file = dir.join(format!("{id}.replay.json"));
            if file.try_exists()? {
                ensure!(
                    fs::symlink_metadata(&file)?.is_file(),
                    "E_PATH: recording link"
                );
            } else {
                ensure!(
                    fs::symlink_metadata(&file)
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                    "E_PATH: invalid recording path"
                );
            }
            Ok(file)
        };
        if matches!(action, "mark" | "export") {
            let s = self
                .worlds
                .get_mut(text(a, "session_id")?)
                .context("E_SESSION: unknown world")?;
            revision(a, &s.revision)?;
            s.last = Instant::now();
            let tape = s
                .recording
                .as_mut()
                .context("E_REPLAY_INVALIDATED: reopen after a live edit, restore or limit")?;
            if action == "mark" {
                tape.mark(text(a, "label")?)?;
                return Ok(json!({"marker":tape.markers.last(),"revision":s.revision}));
            }
            let target = path("recording")?;
            if target.try_exists()? {
                let old = Replay::read(&target)?;
                ensure!(
                    ronin_core::digest(&old)? == ronin_core::digest(tape)?,
                    "E_CONFLICT: choose a new file"
                );
            } else {
                tape.write(&target)?;
            }
            return Ok(
                json!({"artifacts":[target.strip_prefix(&self.root)?],"ticks":tape.inputs.len(),"revision":s.revision}),
            );
        }
        let tape = Replay::read(&path("recording")?)?;
        let cross = a["cross_revision"].as_bool().unwrap_or(false);
        ensure!(
            tape.inputs.len() <= 36000,
            "E_LIMIT: use local CLI for long recordings"
        );
        let mut report = match action {
            "seek" | "context" => crate::replay::inspect(
                &self.root,
                &tape,
                a["tick"].as_u64(),
                if action == "context" {
                    Some(a["before"].as_u64().unwrap_or(8))
                } else {
                    None
                },
                cross,
            )?,
            "compare" => {
                let other = Replay::read(&path("other")?)?;
                ensure!(other.inputs.len() <= 36000, "E_LIMIT: long recording");
                crate::replay::compare(&self.root, &tape, &self.root, &other, cross, None)?
            }
            _ => bail!("E_CONTRACT: mark, export, seek, context or compare"),
        };
        report["revision"] = json!(lock.revision(&p.revision));
        Ok(report)
    }
}
