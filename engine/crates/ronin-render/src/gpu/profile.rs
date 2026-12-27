//! Optional frame instrumentation. A pass timestamp pair brackets scene rendering
//! (the shadow pass, when present, through color/ID/depth). Driver uploads, the
//! HUD blit and native presentation lie outside that interval. Explicit sampling
//! after present records additional synchronization and readback time separately.
//! No map, poll or query resources in ordinary rendering.
use super::{Renderer, w};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

const BYTES: u64 = 2 * size_of::<u64>() as u64;

pub(super) struct Profiler {
    queries: Option<Queries>,
    pub pending: Option<Sample>,
}

pub(super) struct Sample {
    pub submission: w::SubmissionIndex,
    pub tick: u64,
    pub prepare_ms: f64,
    pub encode_ms: f64,
    pub shadows: bool,
    pub hud: bool,
}

struct Queries {
    set: w::QuerySet,
    resolve: w::Buffer,
    readback: w::Buffer,
    period_ns: f64,
}

impl Queries {
    fn new(device: &w::Device, queue: &w::Queue) -> Self {
        let buffer = |label, usage| {
            device.create_buffer(&w::BufferDescriptor {
                label: Some(label),
                size: BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            set: device.create_query_set(&w::QuerySetDescriptor {
                label: Some("scene timestamps"),
                ty: w::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(
                "resolve scene timestamps",
                w::BufferUsages::QUERY_RESOLVE | w::BufferUsages::COPY_SRC,
            ),
            readback: buffer(
                "read scene timestamps",
                w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            ),
            period_ns: f64::from(queue.get_timestamp_period()),
        }
    }

    fn read(
        &self,
        device: &w::Device,
        queue: &w::Queue,
        submission: w::SubmissionIndex,
    ) -> Result<Option<f64>> {
        // A Metal blit resolving counters in the drawing command buffer can
        // race the end-of-fragment sample on Apple M4, returning the previous
        // frame's end time. Resolve only after scene completion. The second
        // wait includes any preceding presentation work on this queue.
        device
            .poll(w::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(10)),
            })
            .context("E_RENDER_PROFILE: scene submission")?;
        let mut encoder = device.create_command_encoder(&w::CommandEncoderDescriptor {
            label: Some("resolve completed frame timestamps"),
        });
        encoder.resolve_query_set(&self.set, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, BYTES);
        let submission = queue.submit([encoder.finish()]);
        let slice = self.readback.slice(..);
        let (sender, done) = mpsc::sync_channel(1);
        slice.map_async(w::MapMode::Read, move |mapped| {
            let _ = sender.send(mapped);
        });
        device
            .poll(w::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(10)),
            })
            .context("E_RENDER_PROFILE: timestamp submission")?;
        done.recv_timeout(Duration::from_secs(1))
            .context("E_RENDER_PROFILE: timestamp timeout")??;
        let mapped = slice.get_mapped_range()?;
        let start = u64::from_le_bytes(mapped[..8].try_into()?);
        let end = u64::from_le_bytes(mapped[8..].try_into()?);
        drop(mapped);
        self.readback.unmap();
        // The counter width is backend dependent. Omit a wrapped sample
        // instead of reporting a duration spanning almost 2^64 ticks.
        Ok(end
            .checked_sub(start)
            .filter(|_| end != u64::MAX)
            .map(|ticks| ticks as f64 * self.period_ns / 1e6))
    }
}

impl Profiler {
    pub fn writes(&self, begin: bool, end: bool) -> Option<w::RenderPassTimestampWrites<'_>> {
        Some(w::RenderPassTimestampWrites {
            query_set: &self.queries.as_ref()?.set,
            beginning_of_pass_write_index: begin.then_some(0),
            end_of_pass_write_index: end.then_some(1),
        })
    }
}

impl Renderer {
    /// Control measurement with normal submission pacing and no query buffers.
    pub fn profile_cpu_only(&mut self) {
        self.profiler = Some(Profiler {
            queries: None,
            pending: None,
        });
    }

    /// Idempotent. Without hardware counters profile CPU work and resource
    /// usage only, leaving GPU time explicitly absent.
    pub fn enable_profiling(&mut self) -> Result<()> {
        ensure!(!self.is_lost(), "E_RENDER_DEVICE_LOST");
        if self.profiler.is_none() {
            let supported = self
                .device
                .features()
                .contains(w::Features::TIMESTAMP_QUERY);
            let queries = supported.then(|| Queries::new(&self.device, &self.queue));
            self.profiler = Some(Profiler {
                queries,
                pending: None,
            });
        }
        Ok(())
    }

    /// Consume the last successful draw once. Call after native presentation
    /// to minimize the measured map/poll wait. Skipped draws are overwritten.
    /// Graphics bytes follow metrics() and exclude profiling/readback buffers.
    pub fn profile_frame(&mut self) -> Result<Value> {
        ensure!(!self.is_lost(), "E_RENDER_DEVICE_LOST");
        let profiler = self
            .profiler
            .as_mut()
            .context("E_RENDER_PROFILE: disabled")?;
        let sample = profiler
            .pending
            .take()
            .context("E_RENDER_PROFILE: draw a frame first")?;
        let (gpu_ms, method, period_ns, wait_ms) = if let Some(q) = &profiler.queries {
            let wait = Instant::now();
            let gpu_ms = match q.read(&self.device, &self.queue, sample.submission) {
                Ok(ms) => ms,
                Err(error) => {
                    // A timeout may leave an outstanding map. Discard the
                    // profiling buffers so a retry gets a clean allocation.
                    self.profiler = None;
                    return Err(error);
                }
            };
            (
                gpu_ms,
                "wgpu_timestamp_query",
                Some(q.period_ns),
                wait.elapsed().as_secs_f64() * 1000.,
            )
        } else {
            (None, "unsupported", None, 0.)
        };
        let stats = &self.stats;
        let submitted =
            stats.triangles * (1 + u64::from(sample.shadows)) + 1 + u64::from(sample.hud);
        Ok(json!({
            "frame":stats.frames, "tick":sample.tick,
            "gpu_ms":gpu_ms, "gpu_method":method, "gpu_timestamp_period_ns":period_ns,
            "gpu_scope":"scene_passes_excluding_hud_and_present", "shadows":sample.shadows,
            "prepare_ms":sample.prepare_ms, "encode_ms":sample.encode_ms, "wait_ms":wait_ms,
            "draw_calls":stats.draw_calls, "triangles":stats.triangles,
            "submitted_triangles":submitted, "instances":stats.instances,
            "graphics_bytes":self.graphics_bytes(), "uploads":stats.uploads, "upload_bytes":stats.upload_bytes
        }))
    }
}

#[test]
#[ignore = "requires a graphics adapter"]
fn scene_timestamps_leave_color_depth_and_ids_unchanged() -> Result<()> {
    let mut renderer = Renderer::offscreen()?;
    let mut frame = super::smoke::triangle();
    let (width, height) = (1280, 720);
    frame.overlay = Some(std::sync::Arc::new(image::RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([200, 90, 30, 20]),
    )));
    assert!(renderer.profile_frame().is_err());
    renderer.draw(&frame, width, height)?;
    let original = renderer.capture(&frame)?.finish(&renderer.device)?;
    renderer.enable_profiling()?;
    assert!(renderer.profile_frame().is_err());
    renderer.draw(&frame, width, height)?;
    renderer.enable_profiling()?;
    let profile = renderer.profile_frame()?;
    let metrics = renderer.metrics();
    println!("{} {}: {profile}", metrics["backend"], metrics["device"]);
    assert!(
        renderer.profile_frame().is_err(),
        "sample was already consumed"
    );
    let capture = renderer.capture(&frame)?.finish(&renderer.device)?;
    assert_eq!(capture.color, original.color);
    assert_eq!(capture.ids, original.ids);
    assert_eq!(capture.depth, original.depth);
    assert_eq!(profile["frame"], 2);
    assert_eq!(profile["tick"], frame.tick);
    assert_eq!(profile["instances"], 1);
    assert_eq!(profile["draw_calls"], 4);
    assert_eq!(profile["triangles"], 1);
    assert_eq!(profile["submitted_triangles"], 4);
    assert_eq!(profile["graphics_bytes"], metrics["estimated_bytes"]);
    assert_eq!(profile["uploads"], 2); // Cached material, mesh and HUD.
    assert_eq!(
        profile["upload_bytes"],
        size_of::<super::InstanceData>() + size_of::<super::Globals>()
    );
    let timestamps = renderer
        .adapter
        .features()
        .contains(w::Features::TIMESTAMP_QUERY);
    if timestamps {
        assert_eq!(profile["gpu_method"], "wgpu_timestamp_query");
        assert!(profile["gpu_ms"].as_f64().is_some_and(|t| t > 0.));
    }
    // A stale end counter can intermittently precede the start on Metal.
    // Keep reporting the correct tick across repeated buffer reuse.
    const REPEATS: u64 = 120;
    for _ in 0..REPEATS {
        frame.tick += 1;
        renderer.draw(&frame, width, height)?;
        let next = renderer.profile_frame()?;
        assert_eq!(next["tick"], frame.tick);
        assert_eq!(next["gpu_ms"].is_number(), timestamps);
    }
    frame.overlay = None;
    frame.shadows = false;
    // Skipped samples must not retain old values, even on a resize.
    renderer.draw(&frame, width, height)?;
    frame.tick += 1;
    renderer.draw(&frame, 640, 360)?;
    let profile = renderer.profile_frame()?;
    assert_eq!(profile["frame"], 4 + REPEATS);
    assert_eq!(profile["tick"], frame.tick);
    assert_eq!(profile["submitted_triangles"], 2);
    assert_eq!(profile["gpu_ms"].is_number(), timestamps);
    // Exercise CPU-only reporting even on adapters with counters.
    renderer.profiler.as_mut().unwrap().queries = None;
    renderer.draw(&frame, 640, 360)?;
    let fallback = renderer.profile_frame()?;
    assert!(fallback["gpu_ms"].is_null());
    assert_eq!(fallback["gpu_method"], "unsupported");
    assert_eq!(fallback["wait_ms"], 0.);
    renderer.recover_offscreen()?;
    renderer.draw(&frame, 640, 360)?;
    let fresh = renderer.profile_frame()?;
    assert_eq!(fresh["frame"], 1);
    assert!(fresh["uploads"].as_u64().unwrap() > 2);
    Ok(())
}
