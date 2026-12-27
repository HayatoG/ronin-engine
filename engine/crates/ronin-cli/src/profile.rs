//! Presented and offscreen workload adapters. Each profile uses a single
//! backend and fixed framing. Short diagnostics never claim sustained results.
use anyhow::{Result, ensure};
use clap::Args;
use glam::Vec3;
use ronin_agent::profile::{self, Bench, Samples, ms};
use ronin_player::Interface;
use ronin_render::{Camera, Extractor, Frame, Renderer};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Args)]
pub struct Profile {
    /// Project scenario, empty, chests_256 or hot_swap
    #[arg(long)]
    scenario: String,
    #[arg(long,default_value="headless",value_parser=["headless","desktop","offscreen"])]
    mode: String,
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long, default_value_t = 720)]
    height: u32,
    /// Two-second render or two-iteration CPU smoke test
    #[arg(long)]
    quick: bool,
    #[arg(long)]
    no_shadows: bool,
    /// Desktop control run with native pacing and no GPU timestamp readback
    #[arg(long)]
    no_readback: bool,
    /// Previous report from an identical workload and device
    #[arg(long)]
    compare: Option<PathBuf>,
    /// Write the report to a new file
    #[arg(long)]
    out: Option<PathBuf>,
}
struct Scene {
    bench: Bench,
    extract: Extractor,
    ui: Interface,
    chase: ronin_render::camera::Chase,
    shadows: bool,
    current: Value,
}
impl Scene {
    fn step(&mut self) -> Result<bool> {
        let fields = self.bench.step()?;
        if self.bench.game.tick() == 1 {
            self.chase = Default::default();
        }
        self.chase.tick(&self.bench.game);
        for (k, v) in fields.as_object().unwrap() {
            self.current[k] =
                json!(self.current[k].as_f64().unwrap_or(0.) + v.as_f64().unwrap_or(0.));
        }
        Ok(true)
    }
    fn frame(&mut self, w: u32, h: u32, alpha: f32) -> Result<Frame> {
        let start = Instant::now();
        let game = &self.bench.game;
        let cam = if self.bench.synthetic {
            let eye = if self.bench.scenario == "chests_256" {
                Vec3::new(0., 22., 16.)
            } else {
                Vec3::new(0., 1.4, 3.3)
            };
            Camera::look(eye, Vec3::new(0., 0.35, 0.), w as f32 / h as f32, false)?
        } else {
            self.chase.view(game, alpha, w, h)?
        };
        let mut frame = self.extract.extract(game, cam)?;
        frame.shadows = self.shadows;
        self.current["extract_ms"] = json!(ms(start));
        self.current["culled"] = json!(frame.culled);
        if !self.bench.synthetic {
            let start = Instant::now();
            let screen = if game.state.flags.victory {
                ronin_ui::Screen::Victory
            } else {
                ronin_ui::Screen::Playing
            };
            self.ui
                .paint(ronin_ui::Model::game(game, screen), w, h, &mut frame)?;
            self.current["ui_ms"] = json!(ms(start));
        }
        Ok(frame)
    }
}
struct Run {
    scene: Scene,
    report: Value,
    all: Samples,
    windows: Vec<Samples>,
    start: Option<Instant>,
    previous: Option<Instant>,
    memory_check: Option<Instant>,
    samples: u64,
    width: u32,
    height: u32,
    warm: f64,
    seconds: f64,
}
impl Run {
    fn sample(&mut self, mut values: Value) -> Result<bool> {
        let now = Instant::now();
        let start = *self.start.get_or_insert(now);
        let frame_ms = self.previous.replace(now).map(ms).unwrap_or(0.);
        let measured = start.elapsed().as_secs_f64() - self.warm;
        let row = std::mem::replace(&mut self.scene.current, json!({}));
        if measured < 0. {
            return Ok(true);
        }
        let slot = ((measured / self.seconds) as usize).min(self.windows.len() - 1);
        if self.samples == 0 || self.report["gpu_method"] != values["gpu_method"] {
            self.report["gpu_method"] = values["gpu_method"].clone();
            self.report["gpu_scope"] = values["gpu_scope"].clone();
        }
        // Sum step segments for the frame. Frames without steps must contribute
        // a zero sample to both percentiles and mean cost per presentation.
        for k in [
            "tick_ms",
            "scheduler_ms",
            "controller_ms",
            "physics_ms",
            "js_ms",
            "digest_ms",
            "commit_ms",
            "animation_ms",
            "ecs_ms",
            "post_physics_ms",
            "publish_ms",
            "other_ms",
            "asset_edit_ms",
            "restart_ms",
        ] {
            values[k] = row.get(k).cloned().unwrap_or(json!(0.));
        }
        for key in ["extract_ms", "ui_ms", "culled"] {
            values[key] = row[key].clone();
        }
        values["frame_ms"] = json!(frame_ms);
        let accounted = ["cpu_ms", "present_ms", "acquire_ms", "wait_ms"]
            .iter()
            .filter_map(|k| values[*k].as_f64())
            .sum::<f64>();
        values["sampled_work_ms"] = json!(accounted);
        values["event_loop_ms"] = json!((frame_ms - accounted).max(0.));
        if self
            .memory_check
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(5))
        {
            values["rss_bytes"] = json!(profile::resident());
            self.memory_check = Some(now);
        }
        for key in ["tick", "frame"] {
            values.as_object_mut().unwrap().remove(key);
        }
        self.samples += 1;
        self.all.push(&values);
        self.windows[slot].push(&values);
        Ok(measured < self.seconds * self.windows.len() as f64)
    }
    fn frame(&mut self, w: u32, h: u32, alpha: f32) -> Result<Frame> {
        ensure!(
            w == self.width && h == self.height,
            "E_PROFILE_RESIZE: expected {}x{}, got {w}x{h}",
            self.width,
            self.height
        );
        self.scene.frame(w, h, alpha)
    }
    fn offscreen(&mut self) -> Result<Value> {
        let mut renderer = Renderer::offscreen()?;
        renderer.enable_profiling()?;
        let mut prev = Instant::now();
        let mut clock = ronin_core::FixedClock::default();
        loop {
            let start = Instant::now();
            let dt = clock.advance(start - prev)?;
            prev = start;
            for _ in 0..dt.ticks {
                self.scene.step()?;
            }
            let frame = self.frame(self.width, self.height, dt.alpha as f32)?;
            renderer.draw(&frame, self.width, self.height)?;
            let cpu = ms(start);
            let mut obs = renderer.profile_frame()?;
            obs["cpu_ms"] = json!(cpu);
            obs["steps"] = json!(dt.ticks);
            obs["lag_ticks"] = json!(dt.lag_ticks);
            if !self.sample(obs)? {
                break;
            }
            let target = Duration::from_secs_f64(1. / 60.);
            if let Some(delay) = target.checked_sub(start.elapsed()) {
                std::thread::sleep(delay);
            }
        }
        let data = renderer.metrics();
        Ok(
            json!({"backend":data["backend"],"adapter":data["device"],"presentation":"offscreen at most 60 Hz, no swapchain","renderer":data}),
        )
    }
}
impl Profile {
    pub fn run(self, root: &Path) -> Result<Value> {
        ensure!(
            !self.no_readback || self.mode == "desktop",
            "E_USAGE: --no-readback requires desktop"
        );
        ensure!(
            self.mode != "headless" || !self.no_shadows,
            "E_USAGE: no shadows in headless mode"
        );
        ensure!(
            self.out.as_ref().is_none_or(|p| !p.exists()),
            "E_CONFLICT: output already exists"
        );
        let mut report = if self.mode == "headless" {
            profile::headless(root, &self.scenario, if self.quick { 2 } else { 20 })?
        } else {
            self.render(root)?
        };
        report["sustained"] =
            json!(!self.quick && !cfg!(debug_assertions) && self.mode != "headless");
        if let Some(p) = &self.compare {
            report["comparison"] = profile::compare(&ronin_agent::author::read(p)?, &report)?;
        }
        if let Some(p) = &self.out {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            use std::io::Write;
            let mut out = std::fs::File::create_new(p)?;
            out.write_all(&serde_json::to_vec_pretty(&report)?)?;
            out.sync_all()?;
            report["artifacts"] = json!([p]);
        }
        Ok(report)
    }
    fn render(&self, root: &Path) -> Result<Value> {
        ensure!(
            (32..=4096).contains(&self.width) && (32..=4096).contains(&self.height),
            "E_LIMIT: profile dimensions"
        );
        let bench = Bench::new(root, &self.scenario)?;
        let report = bench.metadata(&self.mode)?;
        let (warm, seconds, n) = if self.quick {
            (0.5, 1.5, 1)
        } else {
            (30., 60., 3)
        };
        let scene = Scene {
            bench,
            extract: Default::default(),
            ui: Default::default(),
            chase: Default::default(),
            shadows: !self.no_shadows,
            current: json!({}),
        };
        let mut run = Run {
            scene,
            report,
            all: Samples::default(),
            windows: vec![Samples::default(); n],
            start: None,
            previous: None,
            memory_check: None,
            samples: 0,
            width: self.width,
            height: self.height,
            warm,
            seconds,
        };
        let native = if self.mode == "desktop" {
            let cell = RefCell::new(&mut run);
            let mut observer = |v: Value| cell.borrow_mut().sample(v);
            let mut result = ronin_platform::present(
                "Ronin · Performance",
                self.width,
                self.height,
                Some(u64::MAX),
                |_| cell.borrow_mut().scene.step(),
                |w, h, a| cell.borrow_mut().frame(w, h, a),
                Some((!self.no_readback, &mut observer)),
            )?;
            result["presentation"] = json!(if self.no_readback {
                "native winit FIFO sRGB, no readback"
            } else {
                "native winit FIFO sRGB, synchronous profile readback"
            });
            result
        } else {
            run.offscreen()?
        };
        ensure!(
            run.start
                .is_some_and(|t| t.elapsed().as_secs_f64() >= warm + seconds * n as f64)
                && run.samples > 0,
            "E_PROFILE_INCOMPLETE: window closed"
        );
        let mut report = run.report;
        report["metrics"] = run.all.summary();
        report["windows"] = json!(run.windows.iter().map(Samples::summary).collect::<Vec<_>>());
        ensure!(
            report["windows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|w| w["frame_ms"]["samples"].as_u64().unwrap_or(0) > 1),
            "E_PROFILE_INCOMPLETE: missing frames"
        );
        report["frames"] = json!(run.samples);
        report["completed_cycles"] = json!(run.scene.bench.completed);
        report["edits"] = json!(run.scene.bench.edits);
        report["last_digest"] = json!(run.scene.bench.last_digest);
        report["config"] = json!({"backend":native["backend"],"adapter":native["adapter"],"presentation":native["presentation"],"resolution":[run.width,run.height],"quality":"reference","shadows":run.scene.shadows,"warmup_s":warm,"window_s":seconds,"windows":n});
        report["presentation"] = native;
        report["gpu_samples"] = json!(report["metrics"]["gpu_ms"]["samples"].as_u64().unwrap_or(0));
        if report["gpu_method"] == "wgpu_timestamp_query"
            && report["gpu_samples"] != report["frames"]
        {
            report["unverified"] = json!(["one or more GPU durations were unavailable"]);
        }
        report["target_ms"] = json!(1000. / 60.);
        report["within_budget"] = json!(
            report["metrics"]["frame_ms"]["p95"]
                .as_f64()
                .is_some_and(|v| v <= 1000. / 60.)
        );
        profile::finish(&mut report)?;
        Ok(report)
    }
}
