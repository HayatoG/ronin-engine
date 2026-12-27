//! Native desktop presentation. The caller owns gameplay and extraction. The
//! event loop owns input sampling, the fixed clock and all window resources.
mod display;
pub mod gamepad;
mod input;

use anyhow::{Context, Result, ensure};
use display::{Display, Presentation, validate_size};
use input::Controls;
use ronin_core::{FixedClock, InputFrame};
use ronin_render::Frame;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::{Window, WindowId},
};

type Size = PhysicalSize<u32>;

#[derive(Default)]
pub struct DesktopInput {
    /// One-shot F8 and period key presses, never part of the logical frame.
    pub mark: bool,
    pub step_once: bool,
    pub frame: InputFrame,
    pub click: Option<[f32; 2]>,
    pub window: [u32; 2],
}

/// Run on the main thread. One game tick consumes one input sample. A limit
/// of eight presented frames also exercises the real native resize path.
pub fn play(
    title: &str,
    width: u32,
    height: u32,
    max_frames: Option<u64>,
    step: impl FnMut(DesktopInput) -> Result<bool>,
    extract: impl FnMut(u32, u32, f32) -> Result<Frame>,
) -> Result<Value> {
    present(title, width, height, max_frames, step, extract, None)
}
pub type Observer<'a> = dyn FnMut(Value) -> Result<bool> + 'a;
pub fn present(
    title: &str,
    width: u32,
    height: u32,
    max_frames: Option<u64>,
    mut step: impl FnMut(DesktopInput) -> Result<bool>,
    mut extract: impl FnMut(u32, u32, f32) -> Result<Frame>,
    observer: Option<(bool, &mut Observer<'_>)>,
) -> Result<Value> {
    let initial = Size::new(width, height);
    validate_size(initial, 8192)?;
    ensure!(
        max_frames != Some(0),
        "E_LIMIT: expected a positive frame count"
    );
    let event_loop = EventLoop::new().context("E_WINDOW: creating event loop")?;
    let mut app = Player {
        title,
        initial,
        max_frames,
        step: &mut step,
        extract: &mut extract,
        observer,
        window: None,
        display: None,
        size: Size::default(),
        active: false,
        occluded: false,
        focused: false,
        controls: Controls::default(),
        pad: gamepad::Gamepad::new(),
        clock: FixedClock::default(),
        previous: Instant::now(),
        retry: None,
        last_presented: Instant::now(),
        stats: Stats::default(),
        error: None,
    };
    event_loop
        .run_app(&mut app)
        .context("E_WINDOW: event loop")?;
    if let Some(error) = app.error {
        return Err(error);
    }
    let stats = app.stats;
    ensure!(stats.frames > 0, "E_WINDOW: no frame presented");
    ensure!(
        max_frames != Some(8) || stats.frames < 8 || stats.resize > 0,
        "E_RENDER_RESIZE: native resize did not complete"
    );
    Ok(json!({
        "ok":true, "frames":stats.frames, "ticks":app.clock.tick(), "tick_hz":app.clock.hz(),
        "lag_ticks":app.clock.lag_ticks(), "max_lag_ticks":stats.max_lag,
        "resize":stats.resize, "recoveries":stats.recoveries, "retries":stats.retries,
        "width":app.size.width, "height":app.size.height, "backend":stats.backend,
        "gamepad":app.pad.connected(),"adapter":stats.adapter, "renderer":app.display.as_ref().map(|d| d.renderer.metrics())
    }))
}

#[derive(Default)]
struct Stats {
    frames: u64,
    max_lag: u64,
    resize: u64,
    recoveries: u64,
    retries: u64,
    backend: String,
    adapter: String,
}

struct Player<'a, 'b> {
    observer: Option<(bool, &'a mut Observer<'b>)>,
    title: &'a str,
    initial: Size,
    max_frames: Option<u64>,
    step: &'a mut dyn FnMut(DesktopInput) -> Result<bool>,
    extract: &'a mut dyn FnMut(u32, u32, f32) -> Result<Frame>,
    window: Option<Arc<Window>>,
    display: Option<Display>,
    size: Size,
    active: bool,
    occluded: bool,
    focused: bool,
    controls: Controls,
    pad: gamepad::Gamepad,
    clock: FixedClock,
    previous: Instant,
    retry: Option<Instant>,
    last_presented: Instant,
    stats: Stats,
    error: Option<anyhow::Error>,
}

impl Player<'_, '_> {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        self.error = Some(error);
        event_loop.exit();
    }

    fn pause(&mut self) {
        self.controls = Controls::default();
        self.clock.set_paused(true);
        self.retry = None;
    }

    fn recreate(&mut self) {
        // Release the old swapchain before rebuilding both surface and GPU
        // resources. No gameplay state or input history lives in Display.
        self.display = None;
        self.stats.recoveries += 1;
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if !self.active || self.occluded {
            return Ok(());
        }
        let window = self.window.clone().context("E_WINDOW: no native window")?;
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            self.pause();
            return Ok(());
        }
        if self.display.as_ref().is_some_and(|d| d.renderer.is_lost()) {
            self.recreate();
        }
        if let Some(display) = &mut self.display {
            if self.size != size {
                display.configure(size)?;
            }
        } else {
            let mut display = Display::new(&window, size)?;
            if let Some((readback, _)) = &self.observer {
                if *readback {
                    display.renderer.enable_profiling()?;
                } else {
                    display.renderer.profile_cpu_only();
                }
            }
            let info = display.renderer.adapter.get_info();
            self.stats.backend = format!("{:?}", info.backend);
            self.stats.adapter = info.name;
            self.display = Some(display);
            self.previous = Instant::now();
        }
        if self.size.width > 0 && size != self.size {
            self.stats.resize += 1;
        }
        self.size = size;
        let now = Instant::now();
        if self.clock.paused() {
            self.clock.set_paused(false);
            self.previous = now;
        }
        let delta = self.clock.advance(now.duration_since(self.previous))?;
        self.previous = now;
        self.stats.max_lag = self.stats.max_lag.max(delta.lag_ticks);
        let mut close = false;
        for _ in 0..delta.ticks {
            let (mark, step_once) = self.controls.debug_taps();
            let mut frame = self.controls.sample();
            if self.focused {
                self.pad.sample(&mut frame);
            }
            let sample = DesktopInput {
                mark,
                step_once,
                frame,
                click: self.controls.click.take(),
                window: [size.width, size.height],
            };
            if !(self.step)(sample)? {
                close = true;
                break;
            }
        }
        let frame = (self.extract)(size.width, size.height, delta.alpha as f32)?;
        let display = self.display.as_mut().context("E_RENDER_SURFACE")?;
        match display.present(&window, &frame)? {
            Presentation::Presented => {
                if let Some((readback, observer)) = self.observer.as_mut() {
                    let work = now.elapsed().as_secs_f64() * 1000.;
                    let mut data = display.renderer.profile_frame()?;
                    if !*readback {
                        data["gpu_method"] = json!("disabled");
                        data["gpu_scope"] = Value::Null;
                    }
                    data["acquire_ms"] = json!(display.acquire_ms);
                    data["present_ms"] = json!(display.present_ms);
                    data["cpu_ms"] =
                        json!((work - display.acquire_ms - display.present_ms).max(0.));
                    data["lag_ticks"] = json!(delta.lag_ticks);
                    data["steps"] = json!(delta.ticks);
                    close |= !observer(data)?;
                }
                self.stats.frames += 1;
                self.last_presented = Instant::now();
                if close || self.max_frames == Some(self.stats.frames) {
                    event_loop.exit();
                } else if self.max_frames == Some(8) && self.stats.frames == 2 {
                    // Query inner_size on redraw for both synchronous and
                    // event-delivered native size changes.
                    let _ = window.request_inner_size(smoke_resize(size));
                }
            }
            Presentation::Retry => {
                self.stats.retries += 1;
                self.retry = Some(Instant::now() + Duration::from_millis(50));
            }
            Presentation::Reconfigure => {
                display.configure(size)?;
                self.stats.recoveries += 1;
            }
            Presentation::Recreate => self.recreate(),
        }
        Ok(())
    }
}

/// Keep the aspect ratio close to the original and stay within the render target
/// budget even when starting at the maximum supported render size.
fn smoke_resize(size: Size) -> Size {
    if size.width > 256 && size.height > 144 {
        Size::new(size.width - 64, size.height - 36)
    } else {
        Size::new(320, 180)
    }
}

impl ApplicationHandler for Player<'_, '_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let attributes = Window::default_attributes()
                .with_title(self.title)
                .with_inner_size(self.initial)
                .with_min_inner_size(Size::new(1, 1));
            match event_loop
                .create_window(attributes)
                .context("E_WINDOW: creating native window")
            {
                Ok(window) => {
                    self.focused = window.has_focus();
                    self.window = Some(Arc::new(window));
                }
                Err(error) => return self.fail(event_loop, error),
            }
        }
        self.active = true;
        self.occluded = false;
        self.last_presented = Instant::now();
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.active = false;
        self.pause();
        self.display = None;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.window.as_ref().is_none_or(|w| w.id() != id) || event_loop.exiting() {
            return;
        }
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => event_loop.exit(),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused {
                    self.controls = Controls::default();
                }
            }
            WindowEvent::Occluded(hidden) => {
                self.occluded = hidden;
                if hidden {
                    self.pause();
                }
            }
            WindowEvent::Resized(size) if size.width == 0 || size.height == 0 => self.pause(),
            WindowEvent::KeyboardInput { event, .. } if self.focused => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.controls.key(code, event.state.is_pressed());
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if self.focused => self.controls.left_button(state.is_pressed()),
            WindowEvent::CursorMoved { position, .. } if self.focused => {
                self.controls.cursor(Some(position))
            }
            WindowEvent::CursorLeft { .. } => self.controls.cursor(None),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw(event_loop) {
                    self.fail(event_loop, error);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        let deadline = self.last_presented + Duration::from_secs(30);
        let now = Instant::now();
        if self.max_frames.is_some() && now >= deadline {
            return self.fail(
                event_loop,
                anyhow::anyhow!("E_RENDER_TIMEOUT: no presented frame in 30 s"),
            );
        }
        let wake = self
            .retry
            .filter(|at| *at > now)
            .or_else(|| self.max_frames.map(|_| deadline));
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        if !self.active || self.occluded || self.retry.is_some_and(|at| at > now) {
            return;
        }
        self.retry = None;
        if let Some(window) = &self.window {
            let size = window.inner_size();
            if size.width > 0 && size.height > 0 {
                window.request_redraw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_requests_a_different_supported_size() {
        for original in [
            Size::new(1, 1),
            Size::new(320, 180),
            Size::new(1280, 720),
            Size::new(8192, 4096),
        ] {
            let next = smoke_resize(original);
            assert_ne!(original, next);
            assert!(validate_size(next, 8192).is_ok());
        }
    }
}
