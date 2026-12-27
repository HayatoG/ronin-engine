//! A single color/identity/depth pass feeds both presentation and capture.
//! GPU resources are private to a device. Recovery rebuilds them from the
//! next immutable frame, without touching simulation or asset ownership.
mod material;
mod pipeline;
mod profile;

use crate::{Frame, Geometry, Instance, Vertex};
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Vec3};
use material::Materials;
use pipeline::{DEPTH, Pipelines, SHADOW_SIZE, Target};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use wgpu::{self as w, util::DeviceExt};

#[derive(Default)]
struct Counters {
    frames: u64,
    buffer_allocations: u64,
    buffer_reuses: u64,
    texture_allocations: u64,
    texture_decodes: u64,
    texture_reuses: u64,
    instances: u64,
    triangles: u64,
    draw_calls: u64,
    recoveries: u64,
    uploads: u64,
    upload_bytes: u64,
}

impl Counters {
    fn upload(&mut self, bytes: u64) {
        self.uploads += 1;
        self.upload_bytes += bytes;
    }
}

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Globals {
    camera: [f32; 16],
    inverse: [f32; 16],
    light: [f32; 16],
    eye: [f32; 4],
    sun: [f32; 4],
    radiance: [f32; 4],
    forward: [f32; 4],
}

impl Globals {
    fn new(frame: &Frame) -> Result<Self> {
        let camera = frame.camera;
        let inverse = camera.view_proj.inverse();
        let sun = frame.sun.try_normalize().context("E_RENDER: invalid sun")?;
        ensure!(
            inverse.is_finite()
                && camera.eye.is_finite()
                && camera.target.is_finite()
                && frame.light_color.is_finite(),
            "E_RENDER: invalid view or illumination"
        );
        let forward = (camera.target - camera.eye)
            .try_normalize()
            .unwrap_or(Vec3::NEG_Z);
        let up = if sun.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
        // Snap the shadow camera to the texel grid to suppress shimmer as the
        // chase camera moves. A 32 m square covers the reference courtyard.
        let rotation = Mat4::look_to_rh(Vec3::ZERO, -sun, up);
        let center = rotation.transform_point3(camera.target);
        let step = 32. / SHADOW_SIZE as f32;
        let snapped = (center / step).round() * step;
        let view = Mat4::from_translation(-snapped - Vec3::Z * 48.) * rotation;
        let light = Mat4::orthographic_rh(-16., 16., -16., 16., 0.1, 96.) * view;
        Ok(Self {
            camera: camera.view_proj.to_cols_array(),
            inverse: inverse.to_cols_array(),
            light: light.to_cols_array(),
            eye: camera
                .eye
                .extend(camera.orthographic as u8 as f32)
                .to_array(),
            sun: sun.extend(frame.shadows as u8 as f32).to_array(),
            radiance: frame.light_color.max(Vec3::ZERO).extend(0.).to_array(),
            forward: forward.extend(0.).to_array(),
        })
    }
}

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct InstanceData {
    model: [f32; 16],
    normal: [[f32; 4]; 3],
    id: u32,
}

impl TryFrom<&Instance> for InstanceData {
    type Error = anyhow::Error;
    fn try_from(i: &Instance) -> Result<Self> {
        let basis = Mat3::from_mat4(i.model);
        let det = basis.determinant();
        ensure!(
            i.id != 0 && i.model.is_finite() && det != 0. && det.is_finite(),
            "E_RENDER: invalid instance"
        );
        let n = basis.inverse().transpose();
        ensure!(n.is_finite(), "E_RENDER: invalid normal matrix");
        Ok(Self {
            model: i.model.to_cols_array(),
            normal: [
                n.x_axis.extend(0.).to_array(),
                n.y_axis.extend(0.).to_array(),
                n.z_axis.extend(det.signum()).to_array(),
            ],
            id: i.id,
        })
    }
}

struct Mesh {
    vertices: w::Buffer,
    indices: w::Buffer,
    count: u32,
    last: u64,
}
impl Mesh {
    fn upload(device: &w::Device, g: &Geometry, last: u64) -> Result<Self> {
        ensure!(
            !g.vertices.is_empty()
                && !g.indices.is_empty()
                && g.indices.len().is_multiple_of(3)
                && g.indices.iter().all(|i| (*i as usize) < g.vertices.len()),
            "E_RENDER: invalid geometry {}",
            g.key
        );
        let buffer = |contents: &[u8], usage| -> Result<w::Buffer> {
            ensure!(
                contents.len() as u64 <= device.limits().max_buffer_size,
                "E_RENDER: geometry buffer too large"
            );
            Ok(device.create_buffer_init(&w::util::BufferInitDescriptor {
                label: Some(&g.key),
                contents,
                usage,
            }))
        };
        Ok(Self {
            vertices: buffer(bytemuck::cast_slice(&g.vertices), w::BufferUsages::VERTEX)?,
            indices: buffer(bytemuck::cast_slice(&g.indices), w::BufferUsages::INDEX)?,
            count: u32::try_from(g.indices.len())?,
            last,
        })
    }
}

struct Draw {
    key: blake3::Hash,
    material: usize,
    instances: Range<u32>,
    distance: Option<f32>,
}

pub struct Renderer {
    pub adapter: w::Adapter,
    pub device: w::Device,
    pub queue: w::Queue,
    lost: Arc<AtomicBool>,
    pipelines: Pipelines,
    targets: [Target; 3],
    overlay: Option<(Arc<image::RgbaImage>, Target)>,
    blitter: w::util::TextureBlitter,
    sun_depth: Target,
    shadow_map: w::BindGroup,
    globals: w::Buffer,
    camera: w::BindGroup,
    materials: Materials,
    meshes: HashMap<blake3::Hash, Mesh>,
    instances: w::Buffer,
    staging: Vec<InstanceData>,
    draws: Vec<Draw>,
    stats: Counters,
    profiler: Option<profile::Profiler>,
}

fn instance_buffer(device: &w::Device, size: u64) -> w::Buffer {
    device.create_buffer(&w::BufferDescriptor {
        label: Some("transforms and object IDs"),
        size,
        usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Renderer {
    pub fn new(instance: &w::Instance, surface: Option<&w::Surface<'_>>) -> Result<Self> {
        let adapter = pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
            power_preference: w::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .map_err(|e| anyhow::anyhow!("E_NO_RENDER_ADAPTER: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&w::DeviceDescriptor {
            label: Some("Ronin"),
            // Capabilities are negotiated only at device creation. Actual
            // resources are allocated on the explicit opt-in path.
            required_features: adapter.features() & w::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .map_err(|e| anyhow::anyhow!("E_NO_RENDER_ADAPTER: {:?}: {e}", adapter.get_info()))?;
        let lost = Arc::new(AtomicBool::new(false));
        let signal = lost.clone();
        device.set_device_lost_callback(move |_, _| signal.store(true, Ordering::Release));
        let scope = device.push_error_scope(w::ErrorFilter::Validation);
        let pipelines = Pipelines::new(&device);
        let globals = device.create_buffer(&w::BufferDescriptor {
            label: Some("frame globals"),
            size: size_of::<Globals>() as u64,
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera = device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("camera + sun"),
            layout: &pipelines.globals,
            entries: &[w::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let sun_depth = Target::new(
            &device,
            "directional light depth",
            SHADOW_SIZE,
            SHADOW_SIZE,
            DEPTH,
            w::TextureUsages::TEXTURE_BINDING,
        );
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            label: Some("PCF shadows"),
            compare: Some(w::CompareFunction::LessEqual),
            min_filter: w::FilterMode::Linear,
            mag_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_map = device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("shadow map"),
            layout: &pipelines.shadow_map,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(&sun_depth.view),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let instances = instance_buffer(&device, 4096);
        let targets = pipeline::targets(&device, 1, 1);
        if let Some(error) = pollster::block_on(scope.pop()) {
            anyhow::bail!("E_RENDER_PIPELINE: {error}");
        }
        let blitter = w::util::TextureBlitterBuilder::new(&device, pipeline::COLOR)
            .blend_state(w::BlendState::ALPHA_BLENDING)
            .build();
        Ok(Self {
            blitter,
            overlay: None,
            adapter,
            device,
            queue,
            lost,
            pipelines,
            targets,
            sun_depth,
            shadow_map,
            globals,
            camera,
            instances,
            materials: Materials::default(),
            meshes: HashMap::new(),
            draws: vec![],
            staging: vec![],
            profiler: None,
            stats: Counters {
                buffer_allocations: 2,
                texture_allocations: 4,
                ..Default::default()
            },
        })
    }
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
    pub fn recover(
        &mut self,
        instance: &w::Instance,
        surface: Option<&w::Surface<'_>>,
    ) -> Result<()> {
        let mut next = Self::new(instance, surface)?;
        if self.profiler.is_some() {
            next.enable_profiling()?;
        }
        next.stats.recoveries = self.stats.recoveries + 1;
        *self = next;
        Ok(())
    }
    pub fn targets(&self) -> (&w::Texture, &w::Texture, &w::Texture) {
        let [color, ids, depth] = &self.targets;
        (&color.texture, &ids.texture, &depth.texture)
    }

    fn prepare(&mut self, frame: &Frame) -> Result<()> {
        self.draws.clear();
        self.staging.clear();
        let stats = &mut self.stats;
        stats.triangles = 0;
        stats.uploads = 0;
        stats.upload_bytes = 0;
        let limit = self.device.limits().max_buffer_size;
        let max_instances = limit as usize / size_of::<InstanceData>();
        self.meshes.retain(|_, m| stats.frames - m.last <= 120);
        self.materials.prune(stats.frames);
        for batch in &frame.batches {
            if batch.instances.is_empty() {
                continue;
            }
            ensure!(
                self.staging.len() + batch.instances.len() <= max_instances,
                "E_RENDER: too many instances"
            );
            let geometry = &batch.geometry;
            let mut hash = blake3::Hasher::new();
            hash.update(&(geometry.vertices.len() as u64).to_le_bytes());
            hash.update(bytemuck::cast_slice(&geometry.vertices));
            hash.update(bytemuck::cast_slice(&geometry.indices));
            let key = hash.finalize();
            if let Some(mesh) = self.meshes.get_mut(&key) {
                mesh.last = stats.frames;
                stats.buffer_reuses += 2;
            } else {
                let mesh = Mesh::upload(&self.device, geometry, stats.frames)?;
                stats.upload(mesh.vertices.size());
                stats.upload(mesh.indices.size());
                self.meshes.insert(key, mesh);
                stats.buffer_allocations += 2;
            }
            let material = self.materials.acquire(
                &self.device,
                &self.queue,
                &self.pipelines.material,
                &batch.material,
                stats,
            )?;
            let start = self.staging.len() as u32;
            let blend = material::blended(&batch.material);
            for instance in &batch.instances {
                self.staging.push(instance.try_into()?);
                if blend {
                    let distance = frame
                        .camera
                        .eye
                        .distance_squared(instance.model.w_axis.truncate());
                    let end = self.staging.len() as u32;
                    self.draws.push(Draw {
                        key,
                        material,
                        instances: end - 1..end,
                        distance: Some(distance),
                    });
                }
            }
            if !blend {
                self.draws.push(Draw {
                    key,
                    material,
                    instances: start..self.staging.len() as u32,
                    distance: None,
                });
            }
            stats.triangles += (geometry.indices.len() / 3 * batch.instances.len()) as u64;
        }
        self.draws.sort_by(|a, b| match (a.distance, b.distance) {
            (Some(x), Some(y)) => y.total_cmp(&x),
            _ => a.distance.is_some().cmp(&b.distance.is_some()),
        });
        let bytes = bytemuck::cast_slice(&self.staging);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = instance_buffer(
                &self.device,
                (bytes.len() as u64).next_power_of_two().min(limit),
            );
            stats.buffer_allocations += 1;
        } else {
            stats.buffer_reuses += 1;
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&self.instances, 0, bytes);
            stats.upload(bytes.len() as u64);
        }
        stats.instances = self.staging.len() as u64;
        stats.draw_calls = 1 + self.draws.len() as u64 * if frame.shadows { 2 } else { 1 };
        Ok(())
    }
    fn geometry(&self, pass: &mut w::RenderPass<'_>) {
        pass.set_bind_group(0, &self.camera, &[]);
        pass.set_vertex_buffer(1, self.instances.slice(..));
        for draw in &self.draws {
            let mesh = &self.meshes[&draw.key];
            pass.set_bind_group(1, self.materials.group(draw.material), &[]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), w::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.count, 0, draw.instances.clone());
        }
    }

    pub fn draw(&mut self, frame: &Frame, width: u32, height: u32) -> Result<()> {
        ensure!(!self.is_lost(), "E_RENDER_DEVICE_LOST");
        let started = self.profiler.as_mut().map(|profiler| {
            profiler.pending = None;
            Instant::now()
        });
        let max = self.device.limits().max_texture_dimension_2d;
        ensure!(
            width > 0
                && height > 0
                && width.max(height) <= max
                && u64::from(width) * u64::from(height) <= 1 << 25,
            "E_RESOLUTION: unsupported {width}x{height}"
        );
        let globals = Globals::new(frame)?;
        self.prepare(frame)?;
        if self.targets[0].texture.width() != width || self.targets[0].texture.height() != height {
            self.targets = pipeline::targets(&self.device, width, height);
            self.stats.texture_allocations += 3;
        } else {
            self.stats.texture_reuses += 3;
        }
        self.stats.buffer_reuses += 1;
        self.stats.texture_reuses += u64::from(frame.shadows);
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        self.stats.upload(self.globals.size());
        if let Some(rgba) = &frame.overlay {
            ensure!(
                rgba.dimensions() == (width, height),
                "E_HUD: mismatched target"
            );
            if !self
                .overlay
                .as_ref()
                .is_some_and(|(previous, _)| Arc::ptr_eq(previous, rgba))
            {
                let layer = match self.overlay.take() {
                    Some((old, layer)) if old.dimensions() == rgba.dimensions() => {
                        self.stats.texture_reuses += 1;
                        layer
                    }
                    _ => {
                        self.stats.texture_allocations += 1;
                        Target::new(
                            &self.device,
                            "HUD",
                            width,
                            height,
                            pipeline::COLOR,
                            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
                        )
                    }
                };
                self.queue.write_texture(
                    layer.texture.as_image_copy(),
                    rgba.as_raw(),
                    w::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                    layer.texture.size(),
                );
                self.stats.upload(rgba.as_raw().len() as u64);
                self.overlay = Some((rgba.clone(), layer));
            }
        }
        let prepared = started.map(|start| (start, Instant::now()));
        let mut encoder = self
            .device
            .create_command_encoder(&w::CommandEncoderDescriptor {
                label: Some("Ronin frame"),
            });
        if frame.shadows {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("directional shadows"),
                timestamp_writes: self.profiler.as_ref().and_then(|p| p.writes(true, false)),
                depth_stencil_attachment: Some(self.sun_depth.depth()),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipelines.shadow);
            self.geometry(&mut pass);
        }
        {
            let [color, ids, depth] = &self.targets;
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("color, ID and depth"),
                timestamp_writes: self
                    .profiler
                    .as_ref()
                    .and_then(|p| p.writes(!frame.shadows, true)),
                color_attachments: &[color.color(), ids.color()],
                depth_stencil_attachment: Some(depth.depth()),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipelines.sky);
            pass.set_bind_group(0, &self.camera, &[]);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.pipelines.lit);
            pass.set_bind_group(2, &self.shadow_map, &[]);
            self.geometry(&mut pass);
        }
        if frame.overlay.is_some() {
            let view = &self.overlay.as_ref().context("E_HUD: upload")?.1.view;
            self.blitter
                .copy(&self.device, &mut encoder, view, &self.targets[0].view);
            self.stats.draw_calls += 1;
        }
        let submission = self.queue.submit([encoder.finish()]);
        if let (Some(profiler), Some((start, prepared))) = (&mut self.profiler, prepared) {
            profiler.pending = Some(profile::Sample {
                submission,
                tick: frame.tick,
                prepare_ms: prepared.duration_since(start).as_secs_f64() * 1000.,
                encode_ms: prepared.elapsed().as_secs_f64() * 1000.,
                shadows: frame.shadows,
                hud: frame.overlay.is_some(),
            });
        }
        self.stats.frames += 1;
        Ok(())
    }

    fn graphics_bytes(&self) -> u64 {
        let (color, _, _) = self.targets();
        self.overlay
            .as_ref()
            .map_or(0, |(image, _)| image.as_raw().len() as u64)
            + self.instances.size()
            + self.globals.size()
            + self
                .meshes
                .values()
                .map(|m| m.vertices.size() + m.indices.size())
                .sum::<u64>()
            + self.materials.bytes() as u64
            + u64::from(SHADOW_SIZE).pow(2) * 4
            + u64::from(color.width()) * u64::from(color.height()) * 12
    }

    /// Resource counters are cumulative since device creation. Byte estimates
    /// exclude driver overhead, pipelines, transient staging and readback.
    pub fn metrics(&self) -> Value {
        let info = self.adapter.get_info();
        let stats = &self.stats;
        json!({
            "backend":format!("{:?}",info.backend),"device":info.name,"device_type":format!("{:?}",info.device_type),
            "driver":info.driver,"driver_info":info.driver_info,
            "frames":stats.frames,"recoveries":stats.recoveries,"device_lost":self.is_lost(),
            "allocations":stats.buffer_allocations+stats.texture_allocations,
            "reuses":stats.buffer_reuses+stats.texture_reuses,
            "buffer_allocations":stats.buffer_allocations,"buffer_reuses":stats.buffer_reuses,
            "texture_decodes":stats.texture_decodes,"texture_allocations":stats.texture_allocations,"texture_reuses":stats.texture_reuses,
            "estimated_bytes":self.graphics_bytes(),"draw_calls":stats.draw_calls,"instances":stats.instances,
            "triangles":stats.triangles,"shadow_resolution":SHADOW_SIZE
        })
    }
}

#[cfg(test)]
mod smoke {
    use super::*;
    use crate::{Batch, Camera};
    pub(super) fn triangle() -> Frame {
        let eye = Vec3::new(0., 0., 2.);
        let camera = Camera {
            eye,
            target: Vec3::ZERO,
            orthographic: false,
            view_proj: Mat4::perspective_rh(1., 1., 0.1, 100.)
                * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y),
        };
        let geometry = Arc::new(Geometry {
            key: "triangle".into(),
            indices: vec![0, 1, 2],
            vertices: [[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]]
                .map(|position| Vertex {
                    position,
                    normal: [0., 0., 1.],
                    tangent: [1., 0., 0., 1.],
                    uv: [0., 0.],
                })
                .to_vec(),
        });
        Frame {
            tick: 1,
            camera,
            ids: [(23, "triangle".into())].into(),
            batches: vec![Batch {
                geometry,
                material: Default::default(),
                instances: vec![Instance {
                    model: Mat4::IDENTITY,
                    id: 23,
                }],
            }],
            sun: Vec3::new(-0.45, 0.85, 0.6),
            light_color: Vec3::ONE,
            shadows: true,
            culled: 0,
            overlay: None,
        }
    }

    #[test]
    #[ignore = "requires a graphics adapter"]
    fn draw_reuse_resize_recover() -> Result<()> {
        let gpu = w::Instance::default();
        let mut renderer = Renderer::new(&gpu, None)?;
        let mut frame = triangle();
        assert!(renderer.draw(&frame, 0, 128).is_err());
        renderer.draw(&frame, 128, 128)?;
        let metrics = renderer.metrics();
        renderer.draw(&frame, 128, 128)?;
        assert_eq!(metrics["allocations"], renderer.metrics()["allocations"]);
        frame.shadows = false;
        renderer.draw(&frame, 320, 180)?;
        assert_eq!(renderer.targets().0.width(), 320);
        renderer.device.poll(w::PollType::wait_indefinitely())?;
        renderer.recover(&gpu, None)?;
        renderer.draw(&frame, 256, 256)?;
        renderer.device.poll(w::PollType::wait_indefinitely())?;
        assert_eq!(renderer.metrics()["recoveries"], 1);
        Ok(())
    }
}
