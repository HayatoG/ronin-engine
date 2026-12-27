//! Accumulate elapsed nanoseconds times the tick rate. One complete step
//! costs exactly one billion units, avoiding a rounded 16,666,667 ns period.
use crate::Tick;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const UNITS: u32 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameAdvance {
    /// Number of fixed steps the caller should run for this frame.
    pub ticks: u32,
    /// Complete steps still owed. An elapsed duration of zero can drain them.
    pub lag_ticks: Tick,
    /// Present the latest state while behind, otherwise interpolate the remainder.
    pub alpha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct State {
    #[schemars(range(min = 1))]
    hz: u32,
    #[schemars(range(min = 1))]
    max_ticks: u32,
    tick: Tick,
    paused: bool,
    lag_ticks: Tick,
    #[schemars(range(max = 999999999))]
    fraction: u32,
}

/// Presentation state is serializable for pause/resume. Only the tick index
/// and fixed configuration belong in a gameplay digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "State")]
pub struct FixedClock(State);

impl TryFrom<State> for FixedClock {
    type Error = anyhow::Error;
    fn try_from(state: State) -> Result<Self> {
        ensure!(
            state.hz > 0 && state.max_ticks > 0 && state.fraction < UNITS,
            "E_CLOCK: invalid tick rate, frame limit or phase"
        );
        state
            .tick
            .checked_add(state.lag_ticks)
            .context("E_LIMIT: clock overflow")?;
        Ok(Self(state))
    }
}

impl Default for FixedClock {
    fn default() -> Self {
        Self(State {
            hz: 60,
            max_ticks: 8,
            tick: 0,
            paused: false,
            lag_ticks: 0,
            fraction: 0,
        })
    }
}

impl FixedClock {
    pub fn new(hz: u32, max_ticks: u32) -> Result<Self> {
        State {
            hz,
            max_ticks,
            ..Self::default().0
        }
        .try_into()
    }
    pub fn tick(&self) -> Tick {
        self.0.tick
    }
    pub fn hz(&self) -> u32 {
        self.0.hz
    }
    pub fn max_ticks(&self) -> u32 {
        self.0.max_ticks
    }
    pub fn paused(&self) -> bool {
        self.0.paused
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.0.paused = paused;
    }
    pub fn lag_ticks(&self) -> Tick {
        self.0.lag_ticks
    }
    pub fn alpha(&self) -> f64 {
        if self.0.lag_ticks > 0 {
            1.
        } else {
            f64::from(self.0.fraction) / f64::from(UNITS)
        }
    }

    /// Advance exactly the requested number of ticks, even while paused.
    /// No wall time is consulted. Any fractional time and lag remain intact.
    pub fn step(&mut self, ticks: Tick) -> Result<()> {
        let next = self
            .0
            .tick
            .checked_add(ticks)
            .filter(|n| n.checked_add(self.0.lag_ticks).is_some())
            .context("E_LIMIT: tick overflow")?;
        self.0.tick = next;
        Ok(())
    }

    /// Paused frames ignore elapsed wall time. A frame limit caps work, with
    /// no time truncation. Overflow fails before changing any clock fields.
    pub fn advance(&mut self, elapsed: Duration) -> Result<FrameAdvance> {
        let mut ticks = 0;
        if !self.0.paused {
            // Even Duration::MAX in nanoseconds times u32::MAX fits in u128.
            let total = elapsed.as_nanos() * u128::from(self.0.hz) + u128::from(self.0.fraction);
            let incoming =
                Tick::try_from(total / u128::from(UNITS)).context("E_LIMIT: elapsed ticks")?;
            let pending = self
                .0
                .lag_ticks
                .checked_add(incoming)
                .filter(|p| self.0.tick.checked_add(*p).is_some())
                .context("E_LIMIT: tick overflow")?;
            ticks = pending.min(Tick::from(self.0.max_ticks)) as u32;
            self.0.tick += Tick::from(ticks);
            self.0.lag_ticks = pending - Tick::from(ticks);
            self.0.fraction = (total % u128::from(UNITS)) as u32;
        }
        Ok(FrameAdvance {
            ticks,
            lag_ticks: self.lag_ticks(),
            alpha: self.alpha(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovers_without_dropping_steps_or_accumulating_roundoff() -> Result<()> {
        let mut clock = FixedClock::default();
        let advance = clock.advance(Duration::from_secs(1))?;
        assert_eq!(
            advance,
            FrameAdvance {
                ticks: 8,
                lag_ticks: 52,
                alpha: 1.
            }
        );
        while clock.lag_ticks() != 0 {
            assert!(clock.advance(Duration::ZERO)?.ticks <= 8);
        }
        assert_eq!(clock.tick(), 60);
        assert_eq!(clock.alpha(), 0.);
        let mut split = FixedClock::default();
        for _ in 0..1000 {
            split.advance(Duration::from_millis(1))?;
        }
        assert_eq!(clock, split);
        assert_eq!(split.advance(Duration::from_nanos(16_666_666))?.ticks, 0);
        assert_eq!(split.advance(Duration::from_nanos(1))?.ticks, 1);
        assert_eq!(split.alpha(), 2e-8);
        Ok(())
    }
    #[test]
    fn pause_does_not_consume_lag_and_manual_steps_survive_restore() -> Result<()> {
        let mut clock = FixedClock::new(10, 2)?;
        assert_eq!(clock.advance(Duration::from_millis(350))?.lag_ticks, 1);
        clock.set_paused(true);
        assert_eq!(clock.advance(Duration::MAX)?.ticks, 0);
        clock.step(3600)?;
        assert_eq!((clock.tick(), clock.lag_ticks()), (3602, 1));
        let mut restored: FixedClock = serde_json::from_slice(&serde_json::to_vec(&clock)?)?;
        assert_eq!(clock, restored);
        restored.set_paused(false);
        assert_eq!(
            restored.advance(Duration::ZERO)?,
            FrameAdvance {
                ticks: 1,
                lag_ticks: 0,
                alpha: 0.5
            }
        );
        assert_eq!(restored.tick(), 3603);
        Ok(())
    }
    #[test]
    fn invalid_settings_and_overflows_never_change_the_clock() -> Result<()> {
        assert!(FixedClock::new(0, 10).is_err());
        assert!(FixedClock::new(60, 0).is_err());
        let mut clock = FixedClock::default();
        assert!(clock.advance(Duration::MAX).is_err());
        assert_eq!(clock, FixedClock::default());
        clock.step(Tick::MAX)?;
        let saved = clock;
        assert!(clock.step(1).is_err());
        assert!(clock.advance(Duration::from_secs(1)).is_err());
        assert_eq!(clock, saved);
        for (key, value) in [
            ("fraction", UNITS),
            ("lag_ticks", 1),
            ("max_ticks", 0),
            ("hz", 0),
        ] {
            let mut bad = serde_json::to_value(clock)?;
            bad[key] = value.into();
            assert!(serde_json::from_value::<FixedClock>(bad).is_err());
        }
        Ok(())
    }
}
