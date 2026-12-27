use crate::Game;
use ronin_sim::StepTimings;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Timings {
    pub tick: Duration,
    pub simulation: StepTimings,
    pub js: Duration,
}

impl Game {
    /// Elapsed wall time of the last successful Game::step, in milliseconds.
    /// All keys except tick_ms are exclusive. The JS interval covers request
    /// preparation, VM execution and applying the reply. Serializing this
    /// report is outside the measurement. New and restored games start at zero.
    pub fn last_timings(&self) -> Value {
        let t = &self.timings;
        let s = t.simulation;
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        json!({
            "tick_ms":ms(t.tick),
            "scheduler_ms":ms(s.scheduler),
            "controller_ms":ms(s.controller),
            "physics_ms":ms(s.physics),
            "post_physics_ms":ms(s.post_physics.saturating_sub(t.js)),
            "js_ms":ms(t.js),
            "animation_ms":ms(s.animation),
            "commit_ms":ms(s.commit),
            "ecs_ms":ms(s.ecs),
            "digest_ms":ms(s.digest),
            "publish_ms":ms(s.publish),
            "other_ms":ms(t.tick.saturating_sub(s.total)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputFrame, save};
    use anyhow::Result;
    use std::path::Path;

    #[test]
    fn timings_are_exclusive_transient_and_only_commit_on_success() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
        let mut game = Game::open(&root, "courtyard", 48291)?;
        let zero = game.last_timings();
        assert!(
            zero.as_object()
                .unwrap()
                .values()
                .all(|v| v.as_f64() == Some(0.))
        );
        game.step(&InputFrame::default())?;
        let snapshot = game.snapshot();
        let timings = game.last_timings();
        let metrics = timings.as_object().unwrap();
        assert!(
            metrics
                .values()
                .all(|v| v.as_f64().is_some_and(|n| n.is_finite() && n >= 0.))
        );
        let parts: f64 = metrics
            .iter()
            .filter(|(k, _)| *k != "tick_ms")
            .map(|(_, v)| v.as_f64().unwrap())
            .sum();
        assert!((parts - timings["tick_ms"].as_f64().unwrap()).abs() < 1e-8);
        for key in ["physics_ms", "js_ms", "digest_ms"] {
            assert!(timings[key].as_f64().unwrap() > 0., "{timings}");
        }
        let invalid = InputFrame {
            movement: [f32::NAN, 0.],
            ..Default::default()
        };
        assert!(game.step(&invalid).is_err());
        assert_eq!(game.last_timings(), timings);
        assert_eq!(game.snapshot(), snapshot);
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("slot.json");
        save::write(&game, &path)?;
        let loaded = save::read(&root, &path)?;
        assert_eq!(loaded.sim.digest(), game.sim.digest());
        assert_eq!(loaded.last_timings(), zero);
        Ok(())
    }
}
