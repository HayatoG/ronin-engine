//! Presentation shares the offscreen renderer and its sRGB color target.
use anyhow::{Context, Result, bail, ensure};
use ronin_render::{Frame, Renderer};
use std::sync::Arc;
use wgpu::{CurrentSurfaceTexture as Acquired, SurfaceConfiguration, util::TextureBlitter};
use winit::{dpi::PhysicalSize, window::Window};

pub(crate) struct Display {
    pub renderer: Renderer,
    surface: wgpu::Surface<'static>,
    blitter: TextureBlitter,
    config: SurfaceConfiguration,
    pub acquire_ms: f64,
    pub present_ms: f64,
}

pub(crate) enum Presentation {
    Presented,
    Retry,
    Reconfigure,
    Recreate,
}

pub(crate) fn validate_size(size: PhysicalSize<u32>, limit: u32) -> Result<()> {
    ensure!(
        (1..=limit).contains(&size.width)
            && (1..=limit).contains(&size.height)
            && u64::from(size.width) * u64::from(size.height) <= 33_554_432,
        "E_RESOLUTION: unsupported dimensions {} x {}",
        size.width,
        size.height
    );
    Ok(())
}

impl Display {
    pub fn new(window: &Arc<Window>, size: PhysicalSize<u32>) -> Result<Self> {
        ensure!(
            !wgpu::Instance::enabled_backend_features().is_empty(),
            "E_NO_RENDER_ADAPTER: no native backend"
        );
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .context("E_RENDER_SURFACE: cannot create presentation surface")?;
        let renderer = Renderer::new(&instance, Some(&surface))?;
        validate_size(size, renderer.device.limits().max_texture_dimension_2d)?;
        let mut config = surface
            .get_default_config(&renderer.adapter, size.width, size.height)
            .context("E_NO_RENDER_ADAPTER: incompatible window surface")?;
        // Match capture color encoding. Sampling the sRGB target linearizes
        // before writing to the sRGB surface, including BGRA swapchains.
        config.format = surface
            .get_capabilities(&renderer.adapter)
            .formats
            .into_iter()
            .find(wgpu::TextureFormat::is_srgb)
            .context("E_RENDER_SURFACE: no sRGB format")?;
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&renderer.device, &config);
        let blitter = TextureBlitter::new(&renderer.device, config.format);
        Ok(Self {
            renderer,
            surface,
            blitter,
            config,
            acquire_ms: 0.,
            present_ms: 0.,
        })
    }

    pub fn configure(&mut self, size: PhysicalSize<u32>) -> Result<()> {
        validate_size(size, self.renderer.device.limits().max_texture_dimension_2d)?;
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.renderer.device, &self.config);
        Ok(())
    }

    pub fn present(&mut self, window: &Window, frame: &Frame) -> Result<Presentation> {
        let start = std::time::Instant::now();
        let (output, refresh) = match self.surface.get_current_texture() {
            Acquired::Success(output) => (output, false),
            Acquired::Suboptimal(output) => (output, true),
            Acquired::Outdated => return Ok(Presentation::Reconfigure),
            Acquired::Lost => return Ok(Presentation::Recreate),
            Acquired::Timeout | Acquired::Occluded => return Ok(Presentation::Retry),
            Acquired::Validation => bail!("E_RENDER_SURFACE: validation failed during acquisition"),
        };
        self.acquire_ms = start.elapsed().as_secs_f64() * 1000.;
        if let Err(error) = self
            .renderer
            .draw(frame, self.config.width, self.config.height)
        {
            if self.renderer.is_lost() {
                return Ok(Presentation::Recreate);
            }
            return Err(error);
        }
        let present = std::time::Instant::now();
        let renderer = &self.renderer;
        let source = renderer.targets().0.create_view(&Default::default());
        let target = output.texture.create_view(&Default::default());
        let mut commands =
            renderer
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Ronin window blit"),
                });
        // The built-in blitter draws a single full-screen triangle.
        self.blitter
            .copy(&renderer.device, &mut commands, &source, &target);
        renderer.queue.submit([commands.finish()]);
        window.pre_present_notify();
        renderer.queue.present(output);
        if refresh {
            // Reconfigure only after the acquired image has been released.
            self.surface.configure(&renderer.device, &self.config);
        }
        self.present_ms = present.elapsed().as_secs_f64() * 1000.;
        Ok(Presentation::Presented)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforce_positive_surface_and_pixel_budget() {
        for (w, h) in [(0, 1), (1, 0), (8193, 1), (8192, 8192)] {
            assert!(validate_size(PhysicalSize::new(w, h), 8192).is_err());
        }
        for (w, h) in [(1, 1), (1280, 720), (8192, 4096)] {
            assert!(validate_size(PhysicalSize::new(w, h), 8192).is_ok());
        }
    }
}
