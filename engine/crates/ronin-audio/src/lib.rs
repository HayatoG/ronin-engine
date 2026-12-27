//! Original one-shot synthesis for the courtyard and desktop interface.
//!
//! The world bus covers left/right sole impacts, metal key pickup, bolt
//! rattle, a wooden hinge, gate passage, chest clasp, seal stamp and denied
//! interaction. The UI bus has cursor, confirmation and back clicks. All are
//! procedurally generated from filtered noise, friction and damped impacts.
//!
//! Submit one complete presentation batch per simulation tick. Repeated or
//! older batches are skipped, including paused frames and catch-up replay.
//! Call [`Mixer::reset`] after a seek or restart to discard tails and allow
//! a new timeline. Trigger [`Mixer::ui`] on input edges, even when paused.
//!
//! A source position in metres under `event.data["position"]` selects
//! distance attenuation and equal-power stereo panning at trigger time.
//! Yaw is in radians with zero facing -Z. Missing positions use centre.
//! A requested silent backend never queries the host. Device failures fall
//! back to counting presentation events without changing game behaviour.
mod effects;
mod output;

use effects::Effect;
use glam::Vec3;
use output::{Device, Shared, Start};
use ronin_sim::Event;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, atomic::Ordering::Relaxed},
};

pub struct Mixer {
    device: Option<Device>,
    shared: Arc<Shared>,
    fallback: Option<String>,
    last: Option<u64>,
    effects: u64,
    ui: u64,
    duplicates: u64,
    spatial: u64,
    ignored: u64,
    resets: u64,
}

impl Mixer {
    pub fn new(silent: bool) -> Self {
        let shared = Arc::new(Shared::default());
        let (device, fallback) = if silent {
            (None, None)
        } else {
            match output::open(shared.clone()) {
                Ok(device) => (Some(device), None),
                Err(err) => (None, Some(err.to_string())),
            }
        };
        Self {
            device,
            shared,
            fallback,
            last: None,
            effects: 0,
            ui: 0,
            duplicates: 0,
            spatial: 0,
            ignored: 0,
            resets: 0,
        }
    }

    fn audible(&self) -> bool {
        self.device.is_some() && !self.shared.failed.load(Relaxed)
    }

    /// Counts recognized effects once, including while running without audio.
    pub fn tick(&mut self, tick: u64, events: &[Event], listener: [f32; 3], yaw: f32) {
        if self.last.is_some_and(|last| tick <= last) {
            self.duplicates += events.len() as u64;
            return;
        }
        self.last = Some(tick);
        let mut seen = BTreeSet::new();
        for event in events {
            if !seen.insert((&event.entity, &event.name, event.sequence)) {
                self.duplicates += 1;
                continue;
            }
            let Some(effect) = Effect::world(&event.name) else {
                self.ignored += 1;
                continue;
            };
            self.effects += 1;
            let pos = position(&event.data);
            self.spatial += u64::from(pos.is_some());
            if self.audible() {
                let gains = spatial(effect, pos, listener.into(), yaw);
                self.shared.trigger(Start {
                    effect,
                    gains,
                    ui: false,
                });
            }
        }
    }

    pub fn ui(&mut self, name: &str) {
        self.ui += 1;
        if self.audible() {
            self.shared.trigger(Start {
                effect: Effect::ui(name),
                gains: [std::f32::consts::FRAC_1_SQRT_2; 2],
                ui: true,
            });
        }
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.shared.reset();
        self.resets += 1;
    }

    /// Linear bus gains in [0, 1]. Invalid inputs mute the affected bus.
    pub fn volumes(&mut self, effects: f32, ui: f32) {
        self.shared
            .set([effects, ui].map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 0. }));
    }

    /// Cumulative since construction. Resetting a timeline preserves counters.
    pub fn metrics(&self) -> Value {
        let [effects, ui] = self.shared.volumes();
        let enabled = self.audible();
        let fallback = if self.shared.failed.load(Relaxed) {
            Some("Audio stream unavailable")
        } else {
            self.fallback.as_deref()
        };
        json!({
            "backend":if enabled {"cpal"}else{"silent"},"silent":!enabled,"fallback":fallback,
            "sample_rate":self.device.as_ref().map(|d|d.rate),
            "channels":self.device.as_ref().map(|d|d.channels),
            "last_tick":self.last,"resets":self.resets,"volumes":{"effects":effects,"ui":ui},
            "effects":self.effects,"ui":self.ui,"spatial":self.spatial,
            "duplicates":self.duplicates,"ignored":self.ignored,
            "active_voices":if enabled{self.shared.active.load(Relaxed)}else{0},
            "output_frames":self.shared.frames.load(Relaxed),"dropped":self.shared.dropped.load(Relaxed),
            "xruns":self.shared.xruns.load(Relaxed),"peak":f32::from_bits(self.shared.peak.load(Relaxed))
        })
    }
}

fn position(data: &Value) -> Option<Vec3> {
    let [x, y, z] = data.get("position")?.as_array()?.as_slice() else {
        return None;
    };
    let pos = Vec3::new(x.as_f64()? as f32, y.as_f64()? as f32, z.as_f64()? as f32);
    pos.is_finite().then_some(pos)
}

fn spatial(effect: Effect, source: Option<Vec3>, listener: Vec3, yaw: f32) -> [f32; 2] {
    let offset = source.map_or(Vec3::ZERO, |p| p - listener);
    let distance = offset.length();
    let (gain, pan) = if distance.is_finite() && distance > 0.001 && yaw.is_finite() {
        let (s, c) = yaw.sin_cos();
        let pan = Vec3::new(c, 0., s).dot(offset / distance).clamp(-1., 1.);
        ((1. + 0.18 * distance * distance).recip(), pan)
    } else {
        (
            1.,
            match effect {
                Effect::SoleLeft => -0.18,
                Effect::SoleRight => 0.18,
                _ => 0.,
            },
        )
    };
    [1. - pan, 1. + pan].map(|v| gain * (v * 0.5).sqrt())
}

#[cfg(test)]
mod tests;
