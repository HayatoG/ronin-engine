//! The input consumed by the simulation is the sole source of recorded
//! frames. Window events, menu time, audio and annotations stay outside it.
use super::{Session, user_save};
use anyhow::{Result, ensure};
use ronin_core::InputFrame;
use ronin_game::{Game, save};
use ronin_replay::{MAX_TICKS, Replay};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Active {
    path: PathBuf,
    replay: Replay,
    mark_at: Option<u64>,
}

pub(super) struct Recording(Option<Active>);

fn destination(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.file_name().is_some(),
        "E_PATH: expected a recording or save filename"
    );
    let path = std::path::absolute(path)?;
    if let Some(parent) = path.parent()
        && parent.try_exists()?
    {
        return Ok(parent.canonicalize()?.join(path.file_name().unwrap()));
    }
    Ok(path)
}

impl Recording {
    pub(super) fn start(session: &Session, save_path: Option<&Path>) -> Result<Self> {
        let options = &session.options;
        let Some(path) = &options.record else {
            ensure!(
                options.mark_at.is_none(),
                "E_USAGE: --mark-at requires --record"
            );
            return Ok(Self(None));
        };
        ensure!(
            !options.load,
            "E_REPLAY_ORIGIN: --record cannot start from --load"
        );
        let max = if session.inputs.is_empty() {
            MAX_TICKS
        } else {
            session.inputs.len() as u64
        };
        ensure!(
            options.mark_at.is_none_or(|n| n <= max),
            "E_USAGE: marker outside recording"
        );
        let output = destination(path)?;
        if let Some(inputs) = &options.inputs {
            ensure!(
                destination(inputs)? != output,
                "E_CONFLICT: inputs and recording need separate files"
            );
        }
        if let Some(save) = save_path {
            let save = destination(save)?;
            for suffix in ["", ".bak", ".lock"] {
                let mut name = save.as_os_str().to_owned();
                name.push(suffix);
                ensure!(
                    output.as_os_str() != name,
                    "E_CONFLICT: recording would overwrite a save slot"
                );
            }
        }
        let mut replay = Replay::new(&session.root, &session.game)?;
        if options.mark_at == Some(0) {
            replay.mark("mark_at")?;
        }
        Ok(Self(Some(Active {
            path: path.clone(),
            replay,
            mark_at: options.mark_at,
        })))
    }

    pub(super) fn active(&self) -> bool {
        self.0.is_some()
    }

    /// F8 identifies the last completed tick, including while paused.
    pub(super) fn mark(&mut self) -> Result<()> {
        if let Some(active) = &mut self.0 {
            active.replay.mark("F8")?;
        }
        Ok(())
    }

    pub(super) fn step(&mut self, input: &InputFrame, game: &mut Game) -> Result<()> {
        game.step(input)?;
        if let Some(active) = &mut self.0 {
            active.replay.push(input, game)?;
            if active.mark_at == Some(game.tick()) {
                active.replay.mark("mark_at")?;
            }
        }
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<Option<Value>> {
        let Some(active) = self.0.take() else {
            return Ok(None);
        };
        let Active {
            path,
            replay,
            mark_at,
        } = active;
        replay.write(&path)?;
        let ticks = replay.inputs.len() as u64;
        Ok(Some(json!({
            "path":path.to_string_lossy(), "ticks":ticks, "markers":replay.markers,
            "mark_reached":mark_at.map(|n| n <= ticks),
            "bytes":path.metadata()?.len()
        })))
    }
}

/// Both the tool CLI and the standalone player use this path. No desktop
/// resources, including audio and input devices, are opened here.
pub(super) fn headless(session: Session) -> Result<Value> {
    let options = &session.options;
    let path = if options.load || options.save_at.is_some() {
        Some(
            options
                .save
                .clone()
                .map_or_else(|| user_save(&session.game.project.id), Ok)?,
        )
    } else {
        options.save.clone()
    };
    let mut recording = Recording::start(&session, path.as_deref())?;
    let mut game = if options.load {
        save::read(&session.root, path.as_ref().unwrap())?
    } else {
        session.game
    };
    let count = session.inputs.len() as u64;
    let limit = options.frames.unwrap_or(count);
    ensure!(
        limit <= MAX_TICKS && options.frames != Some(0),
        "E_LIMIT: headless frames"
    );
    let ticks = if count == 0 { limit } else { limit.min(count) };
    ensure!(
        options.mark_at.is_none_or(|n| n <= ticks),
        "E_USAGE: marker after headless run"
    );
    let neutral = InputFrame::default();
    for index in game.tick()..ticks {
        let input = session.inputs.get(index as usize).unwrap_or(&neutral);
        recording.step(input, &mut game)?;
        if options.save_at == Some(game.tick()) {
            save::write(&game, path.as_ref().unwrap())?;
        }
    }
    let mut report = json!({"ok":true,"game":game.snapshot(),"mode":"headless"});
    if let Some(record) = recording.finish()? {
        report["record"] = record;
    }
    ensure!(
        !options.expect_victory || game.state.flags.victory,
        "E_VICTORY: reached tick {}",
        game.tick()
    );
    Ok(report)
}
