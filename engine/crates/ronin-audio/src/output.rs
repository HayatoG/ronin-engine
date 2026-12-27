//! A bounded mailbox separates presentation from the output callback. The
//! callback never waits on a game lock or allocates a new voice buffer.
use super::effects::{EFFECTS, Effect};
use anyhow::{Context, Result, ensure};
use cpal::{
    FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
};

const CAPACITY: usize = 32;
#[derive(Clone, Copy)]
pub(crate) struct Start {
    pub effect: Effect,
    pub gains: [f32; 2],
    pub ui: bool,
}

struct Inbox {
    epoch: u64,
    pending: Vec<Start>,
    volumes: [f32; 2],
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            epoch: 0,
            pending: Vec::with_capacity(CAPACITY),
            volumes: [0.82, 0.72],
        }
    }
}

#[derive(Default)]
pub(crate) struct Shared {
    inbox: Mutex<Inbox>,
    pub dropped: AtomicU64,
    pub frames: AtomicU64,
    pub active: AtomicUsize,
    pub failed: AtomicBool,
    pub xruns: AtomicU64,
    pub peak: AtomicU32,
}

impl Shared {
    pub fn trigger(&self, start: Start) {
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        if inbox.pending.len() < CAPACITY {
            inbox.pending.push(start);
        } else {
            self.dropped.fetch_add(1, Relaxed);
        }
    }
    pub fn volumes(&self) -> [f32; 2] {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).volumes
    }
    pub fn set(&self, gains: [f32; 2]) {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner()).volumes = gains;
    }
    pub fn reset(&self) {
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        inbox.epoch = inbox.epoch.wrapping_add(1);
        inbox.pending.clear();
        self.active.store(0, Relaxed);
    }
}

struct Voice {
    start: Start,
    cursor: usize,
}

struct Render {
    shared: Arc<Shared>,
    clips: [Box<[f32]>; EFFECTS.len()],
    epoch: u64,
    voices: Vec<Voice>,
    volumes: [f32; 2],
}

impl Render {
    fn new(shared: Arc<Shared>, rate: u32) -> Self {
        Self {
            shared,
            clips: EFFECTS.map(|fx| fx.render(rate)),
            epoch: 0,
            voices: Vec::with_capacity(CAPACITY),
            volumes: [0.; 2],
        }
    }
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], channels: usize) {
        data.fill(T::EQUILIBRIUM);
        if self.shared.failed.load(Relaxed) {
            return;
        }
        if let Ok(mut inbox) = self.shared.inbox.try_lock() {
            if inbox.epoch != self.epoch {
                self.epoch = inbox.epoch;
                self.voices.clear();
            }
            self.volumes = inbox.volumes;
            for start in inbox.pending.drain(..) {
                if self.voices.len() == CAPACITY {
                    self.shared.dropped.fetch_add(1, Relaxed);
                } else {
                    self.voices.push(Voice { start, cursor: 0 });
                }
            }
        }
        let mut peak = 0f32;
        for frame in data.chunks_exact_mut(channels) {
            if self.voices.is_empty() {
                break;
            }
            let mut output = [0f32; 2];
            self.voices.retain_mut(|voice| {
                let start = voice.start;
                let pcm = &self.clips[start.effect as usize];
                let sample = pcm[voice.cursor] * self.volumes[usize::from(start.ui)];
                output[0] += sample * start.gains[0];
                output[1] += sample * start.gains[1];
                voice.cursor += 1;
                voice.cursor < pcm.len()
            });
            // Smooth saturation bounds simultaneous impacts, without clipping.
            let [l, r] = output.map(|x| x / (1. + x.abs()));
            peak = peak.max(l.abs()).max(r.abs());
            if channels == 1 {
                frame[0] = T::from_sample((l + r) * 0.5);
            } else {
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(r);
            }
        }
        self.shared.peak.fetch_max(peak.to_bits(), Relaxed);
        self.shared.active.store(self.voices.len(), Relaxed);
        self.shared
            .frames
            .fetch_add((data.len() / channels) as u64, Relaxed);
    }
}

pub(crate) struct Device {
    _stream: cpal::Stream,
    pub rate: u32,
    pub channels: u16,
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<Shared>,
) -> Result<cpal::Stream> {
    let channels = usize::from(config.channels);
    let mut render = Render::new(shared.clone(), config.sample_rate);
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _| render.fill(data, channels),
        move |err| match err.kind() {
            cpal::ErrorKind::Xrun => {
                shared.xruns.fetch_add(1, Relaxed);
            }
            cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged => {}
            _ => shared.failed.store(true, Relaxed),
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

pub(crate) fn open(shared: Arc<Shared>) -> Result<Device> {
    let device = cpal::default_host()
        .default_output_device()
        .context("No output device")?;
    let supported = device.default_output_config()?;
    let config = supported.config();
    let channels = config.channels;
    let rate = config.sample_rate;
    ensure!(
        (8000..=384000).contains(&rate) && (1..=32).contains(&channels),
        "Unsupported audio configuration"
    );
    let output = match supported.sample_format() {
        SampleFormat::F32 => stream::<f32>(&device, config, shared),
        SampleFormat::F64 => stream::<f64>(&device, config, shared),
        SampleFormat::I16 => stream::<i16>(&device, config, shared),
        SampleFormat::I24 => stream::<cpal::I24>(&device, config, shared),
        SampleFormat::I32 => stream::<i32>(&device, config, shared),
        SampleFormat::U16 => stream::<u16>(&device, config, shared),
        _ => anyhow::bail!("Unsupported audio sample format"),
    }?;
    Ok(Device {
        _stream: output,
        rate,
        channels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_buses_reset_queued_and_active_sounds() {
        let state = Arc::new(Shared::default());
        let mut output = Render::new(state.clone(), 44_100);
        let mut buffer = [0f32; 512];
        let left = Start {
            effect: Effect::Key,
            gains: [1., 0.],
            ui: false,
        };
        let right = Start {
            effect: Effect::Confirm,
            gains: [0., 1.],
            ui: true,
        };
        state.set([0., 1.]);
        state.trigger(left);
        state.trigger(right);
        output.fill(&mut buffer, 2);
        let (samples, _) = buffer.as_chunks::<2>();
        assert!(samples.iter().all(|[l, _]| *l == 0.));
        assert!(samples.iter().any(|[_, r]| r.abs() > 0.01));
        state.set([1., 0.]);
        output.fill(&mut buffer, 2);
        let (samples, _) = buffer.as_chunks::<2>();
        assert!(samples.iter().any(|[l, _]| l.abs() > 0.01));
        assert!(samples.iter().all(|[_, r]| *r == 0.));
        assert_eq!(state.active.load(Relaxed), 2);
        state.trigger(left);
        state.reset();
        output.fill(&mut buffer, 2);
        assert!(buffer.iter().all(|v| *v == 0.));
        assert_eq!(state.active.load(Relaxed), 0);
        assert_eq!(state.frames.load(Relaxed), 768);
    }

    #[test]
    fn bounded_polyphony_and_device_loss_produce_valid_pcm() {
        let state = Arc::new(Shared::default());
        let mut output = Render::new(state.clone(), 8000);
        for _ in 0..100 {
            state.trigger(Start {
                effect: Effect::Cursor,
                gains: [1.; 2],
                ui: true,
            });
        }
        let mut buffer = [0i16; 1200];
        output.fill(&mut buffer, 1);
        assert!(buffer.iter().any(|v| v.abs() > 1000));
        assert_eq!(state.dropped.load(Relaxed), 100 - CAPACITY as u64);
        assert_eq!(state.active.load(Relaxed), 0);
        let peak = f32::from_bits(state.peak.load(Relaxed));
        assert!(peak > 0.4 && peak < 1.);
        state.failed.store(true, Relaxed);
        let mut unsigned = [0u16; 512];
        output.fill(&mut unsigned, 2);
        assert!(unsigned.iter().all(|&v| v == 32768));
    }
}
