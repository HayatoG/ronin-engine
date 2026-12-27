//! Original, non-musical effects. Generate short dry samples once, before
//! opening the stream. No imported recordings, file access or audio assets.
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    SoleLeft,
    SoleRight,
    Key,
    Bolt,
    Hinge,
    Pass,
    Clasp,
    Offering,
    Denied,
    Cursor,
    Confirm,
    Back,
}

pub(crate) const EFFECTS: [Effect; 12] = [
    Effect::SoleLeft,
    Effect::SoleRight,
    Effect::Key,
    Effect::Bolt,
    Effect::Hinge,
    Effect::Pass,
    Effect::Clasp,
    Effect::Offering,
    Effect::Denied,
    Effect::Cursor,
    Effect::Confirm,
    Effect::Back,
];

impl Effect {
    pub fn world(name: &str) -> Option<Self> {
        Some(match name {
            "foot_left" => Self::SoleLeft,
            "foot_right" => Self::SoleRight,
            "key_collected" => Self::Key,
            "gate_denied" => Self::Bolt,
            "gate_opened" => Self::Hinge,
            "gate_crossed" => Self::Pass,
            "seal_collected" => Self::Clasp,
            "victory" => Self::Offering,
            "interaction_denied" => Self::Denied,
            _ => return None,
        })
    }
    pub fn ui(name: &str) -> Self {
        match name {
            "confirm" | "start" | "resume" | "select" => Self::Confirm,
            "pause" | "back" | "exit" | "cancel" => Self::Back,
            _ => Self::Cursor,
        }
    }

    pub fn render(self, rate: u32) -> Box<[f32]> {
        use Effect::*;
        let seconds = match self {
            SoleLeft | SoleRight => 0.18,
            Key => 0.41,
            Bolt => 0.36,
            Hinge => 1.,
            Pass => 0.28,
            Clasp => 0.42,
            Offering => 1.15,
            Denied => 0.17,
            Cursor => 0.061,
            Confirm => 0.111,
            Back => 0.146,
        };
        let frames = (seconds * rate as f32).ceil() as usize;
        let mut noise = 0xf120c29d_u32.wrapping_add(self as u32);
        let mut low = 0.;
        let mut high = 0.;
        let [bass, treble] = [330., 3900.].map(|hz| 1. - (-TAU * hz / rate as f32).exp());
        let mut pcm = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = i as f32 / rate as f32;
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let white = (noise as i32) as f32 / i32::MAX as f32;
            low += (white - low) * bass;
            high += (white - high) * treble;
            let grit = high - low;
            let attack = |delay: f32, decay: f32| {
                let x = (t - delay).max(0.);
                (1. - (-1600. * x).exp()) * (-x / decay).exp()
            };
            let mode = |delay: f32, hz: f32, sweep: f32, decay: f32| {
                let x = (t - delay).max(0.);
                (TAU * (hz * x + 0.5 * sweep * x * x)).sin() * attack(delay, decay)
            };
            let value = match self {
                // Heel impact with a short trailing scrape.
                SoleLeft | SoleRight => {
                    let strain = if self == SoleLeft { 127. } else { 142. };
                    0.43 * mode(0., strain, -580., 0.031)
                        + 0.55 * low * attack(0., 0.065)
                        + 0.29 * grit * attack(0.023, 0.035)
                }
                // Small metal object striking a second one, with an inharmonic tail.
                Key => {
                    0.31 * mode(0., 1847., -80., 0.034)
                        + 0.13 * mode(0., 3028., -107., 0.062)
                        + 0.19 * mode(0.056, 2139., -34., 0.079)
                        + 0.28 * grit * attack(0.056, 0.016)
                }
                Bolt => {
                    0.45 * mode(0., 198., -751., 0.039)
                        + 0.38 * grit * attack(0., 0.024)
                        + 0.32 * mode(0.094, 312., -1101., 0.042)
                        + 0.3 * grit * attack(0.094, 0.031)
                }
                // Wooden stop, friction modulated by a rough hinge, final stop.
                Hinge => {
                    let wobble = (TAU * (14. * t - 4.1 * t * t)).sin();
                    let drag = (t * 8.).min(1.) * (1. - t).sqrt();
                    0.49 * mode(0., 173., -490., 0.059)
                        + 0.23 * grit * attack(0., 0.035)
                        + drag
                            * (0.64 * low
                                + 0.071 * grit
                                + 0.11 * (TAU * (268. * t - 79. * t * t) + 1.6 * wobble).sin())
                            * (0.78 + 0.22 * wobble)
                        + 0.3 * mode(0.86, 86., -216., 0.043)
                }
                Pass => low * 0.78 * (t * 10.).min(1.) * attack(0., 0.09),
                Clasp => {
                    0.44 * mode(0., 139., -380., 0.055)
                        + 0.23 * grit * attack(0., 0.027)
                        + 0.19 * mode(0.048, 658., -77., 0.057)
                        + 0.11 * mode(0.048, 2107., -68., 0.038)
                }
                // A single seal stamp with a dispersing air burst.
                Offering => {
                    0.56 * mode(0., 105., -290., 0.085)
                        + 0.32 * grit * attack(0., 0.021)
                        + 0.22 * mode(0.013, 503., -36., 0.19)
                        + 0.12 * mode(0.013, 1253., -20., 0.127)
                        + 0.57 * (low + 0.12 * grit) * attack(0.045, 0.32)
                }
                Denied => 0.24 * mode(0., 274., -1021., 0.039) + 0.16 * grit * attack(0., 0.029),
                Cursor => 0.19 * mode(0., 1327., -3100., 0.011) + 0.35 * grit * attack(0., 0.008),
                Confirm => 0.31 * mode(0., 845., -1490., 0.023) + 0.23 * grit * attack(0., 0.012),
                Back => 0.29 * mode(0., 442., -1782., 0.029) + 0.26 * low * attack(0., 0.031),
            };
            let release = ((frames - 1 - i) as f32 / (0.006 * rate as f32)).min(1.);
            pcm.push(value * release);
        }
        pcm.into_boxed_slice()
    }
}
