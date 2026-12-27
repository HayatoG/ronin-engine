//! Offscreen GPU preview for preprojected triangles. The default build does
//! not link wgpu or open a graphics device.
#![cfg(feature = "gpu")]
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{sync::mpsc, time::Duration};
use wgpu::{self as gpu, util::DeviceExt};

const COLOR: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: gpu::TextureFormat = gpu::TextureFormat::Depth32Float;
type Vertex = [f32; 12];

/// Default isometric preview. See [render_with_view] for the vertex format.
pub fn render(vertices: &[Vertex], size: u32) -> Result<(RgbaImage, String)> {
    render_with_view(vertices, size, [1., 0.78, 1.4])
}

/// Each triangle supplies NDC xyz (depth 0 near, 1 far), world normal xyz,
/// linear base RGBA, metallic and roughness. The orthographic eye vector points
/// from surface to camera in world space. The returned image has sRGB colors.
pub fn render_with_view(
    vertices: &[Vertex],
    size: u32,
    eye: [f32; 3],
) -> Result<(RgbaImage, String)> {
    ensure!(
        (1..=4096).contains(&size),
        "E_LIMIT: preview side must be 1..4096"
    );
    ensure!(
        !vertices.is_empty() && vertices.len().is_multiple_of(3),
        "E_GEOMETRY: expected triangles"
    );
    ensure!(vertices.len() <= 15_000_000, "E_LIMIT: too many triangles");
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>();
    ensure!(
        (1e-12..f32::MAX).contains(&norm(&eye)),
        "E_CAMERA: invalid eye direction"
    );
    ensure!(
        vertices.iter().all(|p| p.iter().all(|x| x.is_finite())
            && (1e-12..f32::MAX).contains(&norm(&p[3..6]))
            && (0.0..=1.0).contains(&p[2])
            && p[6..].iter().all(|x| (0.0..=1.0).contains(x))),
        "E_GEOMETRY: invalid position, normal or material"
    );
    ensure!(
        !gpu::Instance::enabled_backend_features().is_empty(),
        "E_NO_RENDER_ADAPTER: no native backend"
    );
    let instance = gpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&gpu::RequestAdapterOptions::default()))
            .context("E_NO_RENDER_ADAPTER: no compatible offscreen adapter")?;
    let info = adapter.get_info();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&gpu::DeviceDescriptor::default()))
            .context("E_NO_RENDER_ADAPTER: device creation failed")?;
    ensure!(
        size <= device.limits().max_texture_dimension_2d
            && size_of_val(vertices) as u64 <= device.limits().max_buffer_size,
        "E_LIMIT: requested preview exceeds device limits"
    );
    let validation = device.push_error_scope(gpu::ErrorFilter::Validation);
    let result = draw(&device, &queue, vertices, size, eye);
    if let Some(err) = pollster::block_on(validation.pop()) {
        anyhow::bail!("E_RENDER_VALIDATION: {err}");
    }
    Ok((result?, format!("{} ({:?})", info.name, info.backend)))
}

fn pipeline(device: &gpu::Device) -> gpu::RenderPipeline {
    let shader = device.create_shader_module(gpu::include_wgsl!("material.wgsl"));
    device.create_render_pipeline(&gpu::RenderPipelineDescriptor{
        label:Some("Ronin PBR"),
        layout:None,
        vertex:gpu::VertexState{
            module:&shader,
            entry_point:Some("vertex"),
            compilation_options:Default::default(),
            buffers:&[Some(gpu::VertexBufferLayout{
                array_stride:size_of::<Vertex>() as u64,
                step_mode:gpu::VertexStepMode::Vertex,
                attributes:&gpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4,3=>Float32x2],
            })],
        },
        fragment:Some(gpu::FragmentState{
            module:&shader,
            entry_point:Some("fragment"),
            compilation_options:Default::default(),
            targets:&[Some(gpu::ColorTargetState{
                format:COLOR,
                blend:Some(gpu::BlendState::ALPHA_BLENDING),
                write_mask:gpu::ColorWrites::ALL,
            })],
        }),
        primitive:Default::default(),
        depth_stencil:Some(gpu::DepthStencilState{
            format:DEPTH,depth_write_enabled:Some(true),depth_compare:Some(gpu::CompareFunction::LessEqual),
            stencil:Default::default(),bias:Default::default(),
        }),
        multisample:Default::default(),multiview_mask:None,cache:None,
    })
}

fn draw(
    device: &gpu::Device,
    queue: &gpu::Queue,
    vertices: &[Vertex],
    size: u32,
    eye: [f32; 3],
) -> Result<RgbaImage> {
    let extent = gpu::Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: 1,
    };
    let target = |format, usage| {
        device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        })
    };
    let color = target(COLOR, gpu::TextureUsages::COPY_SRC);
    let depth = target(DEPTH, gpu::TextureUsages::empty());
    let pipeline = pipeline(device);
    let camera = device.create_buffer_init(&gpu::util::BufferInitDescriptor {
        label: Some("camera direction"),
        contents: bytemuck::cast_slice(&[eye[0], eye[1], eye[2], 0.]),
        usage: gpu::BufferUsages::UNIFORM,
    });
    let group = device.create_bind_group(&gpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[gpu::BindGroupEntry {
            binding: 0,
            resource: camera.as_entire_binding(),
        }],
    });
    // Only allocate a sorted copy for blended geometry. Centroid sorting is
    // approximate for intersecting translucent surfaces.
    let mut sorted = Vec::new();
    let data = if vertices.iter().any(|p| p[9] < 1.) {
        sorted.extend_from_slice(vertices.as_chunks::<3>().0);
        sorted.sort_by(|a, b| {
            let z = |tri: &[Vertex; 3]| {
                if tri.iter().all(|v| v[9] == 1.) {
                    4.
                } else {
                    tri.iter().map(|v| v[2]).sum::<f32>()
                }
            };
            z(b).total_cmp(&z(a))
        });
        sorted.as_flattened()
    } else {
        vertices
    };
    let buffer = device.create_buffer_init(&gpu::util::BufferInitDescriptor {
        label: Some("projected triangles"),
        contents: bytemuck::cast_slice(data),
        usage: gpu::BufferUsages::VERTEX,
    });
    let stride = (4 * size).next_multiple_of(gpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let staging = device.create_buffer(&gpu::BufferDescriptor {
        label: Some("sRGB readback"),
        size: u64::from(stride) * u64::from(size),
        usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Ronin offscreen"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: &color.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Clear(gpu::Color {
                        r: 0.012,
                        g: 0.019,
                        b: 0.030,
                        a: 1.,
                    }),
                    store: gpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(gpu::RenderPassDepthStencilAttachment {
                view: &depth.create_view(&Default::default()),
                stencil_ops: None,
                depth_ops: Some(gpu::Operations {
                    load: gpu::LoadOp::Clear(1.),
                    store: gpu::StoreOp::Discard,
                }),
            }),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
    }
    encoder.copy_texture_to_buffer(
        color.as_image_copy(),
        gpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        extent,
    );
    let index = queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::sync_channel(1);
    let slice = staging.slice(..);
    slice.map_async(gpu::MapMode::Read, move |state| {
        let _ = tx.send(state);
    });
    device.poll(gpu::PollType::Wait {
        submission_index: Some(index),
        timeout: Some(Duration::from_secs(15)),
    })?;
    rx.recv_timeout(Duration::from_secs(1))
        .context("E_RENDER: no readback callback")??;
    let mapped = slice.get_mapped_range()?;
    let mut pixels = Vec::with_capacity((4 * size * size) as usize);
    for row in mapped.chunks_exact(stride as usize) {
        pixels.extend_from_slice(&row[..(4 * size) as usize]);
    }
    drop(mapped);
    staging.unmap();
    RgbaImage::from_raw(size, size, pixels).context("E_RENDER: incomplete readback")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle(radius: f32, depth: f32, color: [f32; 3]) -> [Vertex; 3] {
        [[-radius, -radius], [radius, -radius], [0., radius]].map(|[x, y]| {
            [
                x, y, depth, 0., 0., 1., color[0], color[1], color[2], 1., 0., 0.6,
            ]
        })
    }

    #[test]
    fn real_offscreen_depth_and_padded_readback() -> Result<()> {
        let near = triangle(0.45, 0.20, [1., 0., 0.]);
        let far = triangle(0.96, 0.85, [0., 1., 0.]);
        // Draw the occluder first. Without depth testing, green covers red.
        let vertices = [near, far].concat();
        let (image, backend) = render(&vertices, 129)?;
        let center = image.get_pixel(64, 64).0;
        let behind = image.get_pixel(64, 110).0;
        let clear = image.get_pixel(0, 0).0;
        eprintln!("Adapter {backend}; near {center:?} far {behind:?} clear {clear:?}");
        assert_eq!(image.dimensions(), (129, 129));
        assert!(center[0] > 135 && center[1] < 65);
        assert!(behind[1] > 135 && behind[0] < 65);
        assert!(clear[2] > clear[0] && clear[2] < 65 && clear[3] == 255);
        Ok(())
    }

    #[test]
    fn rejects_bad_input_before_opening_device() {
        let mut tri = triangle(0.5, 0.5, [0.5; 3]);
        assert!(render(&tri[..2], 32).is_err());
        assert!(render(&tri, 0).is_err());
        tri[0][10] = f32::NAN;
        assert!(render(&tri, 32).is_err());
    }

    #[test]
    fn surface_parameters_control_the_rendered_light() -> Result<()> {
        // Identical gray triangles with the same normal and three materials.
        let mut vertices = Vec::new();
        for (x, metal, rough) in [(-0.65, 0., 0.15), (0., 1., 0.15), (0.65, 1., 0.7)] {
            for mut vertex in triangle(0.28, 0.4, [0.45; 3]) {
                vertex[0] += x;
                vertex[10] = metal;
                vertex[11] = rough;
                vertices.push(vertex);
            }
        }
        let (image, backend) = render_with_view(&vertices, 128, [0., 0., 1.])?;
        let [matte, smooth_metal, rough_metal] = [22, 64, 105].map(|x| image.get_pixel(x, 64).0[0]);
        eprintln!(
            "Adapter {backend}, dielectric {matte}, smooth metal {smooth_metal}, rough metal {rough_metal}"
        );
        // Off-specular smooth metal receives very little direct light.
        assert!(matte.abs_diff(smooth_metal) > 10);
        assert!(rough_metal.abs_diff(smooth_metal) > 5);
        Ok(())
    }
}
