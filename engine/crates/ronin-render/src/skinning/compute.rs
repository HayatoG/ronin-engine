use super::*;
use bytemuck::{Pod, Zeroable};
use glam::Quat;
use std::{sync::mpsc, time::Duration};
use wgpu::{self as w, util::DeviceExt};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    base: [f32; 4],
    ranges: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Set {
    indices: [u32; 4],
    weights: [f32; 4],
}

// Matching WGSL storage layout for both Node and Joint.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MatrixLink {
    matrix: [f32; 16],
    link: [u32; 4],
}

impl MatrixLink {
    fn new(matrix: [f32; 16], link: u32) -> Self {
        Self {
            matrix,
            link: [link, 0, 0, 0],
        }
    }
}

pub(super) struct Compute {
    pipeline: w::ComputePipeline,
    layout: w::BindGroupLayout,
}

impl Compute {
    pub fn new(device: &w::Device) -> Result<Self> {
        let guard = device.push_error_scope(w::ErrorFilter::Validation);
        let module = device.create_shader_module(w::include_wgsl!("positions.wgsl"));
        let pipeline = device.create_compute_pipeline(&w::ComputePipelineDescriptor {
            label: Some("Ronin morph + linear blend skinning"),
            layout: None,
            module: &module,
            entry_point: Some("skin"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(guard.pop()) {
            anyhow::bail!("E_SKIN_COMPUTE: {e}");
        }
        let layout = pipeline.get_bind_group_layout(0);
        Ok(Self { pipeline, layout })
    }

    /// One dispatch and readback per sampled pose, outside the presentation loop.
    pub fn evaluate(&self, renderer: &Renderer, inputs: &Inputs) -> Result<Vec<[f32; 4]>> {
        let device = &renderer.device;
        ensure!(!renderer.is_lost(), "E_RENDER_DEVICE_LOST");
        let groups = u32::try_from(inputs.vertices.len())?.div_ceil(64);
        ensure!(
            groups > 0 && groups <= device.limits().max_compute_workgroups_per_dimension,
            "E_LIMIT: skinning workgroups"
        );
        let size = inputs.vertices.len() as u64 * 16;
        let mut buffers = [
            bytemuck::cast_slice(&inputs.vertices),
            bytemuck::cast_slice(&inputs.morphs),
            bytemuck::cast_slice(&inputs.sets),
            bytemuck::cast_slice(&inputs.joints),
            bytemuck::cast_slice(&inputs.nodes),
        ]
        .map(|contents| {
            device.create_buffer_init(&w::util::BufferInitDescriptor {
                label: Some("skin inputs"),
                contents,
                usage: w::BufferUsages::STORAGE,
            })
        })
        .to_vec();
        let create = |label, usage| {
            device.create_buffer(&w::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        buffers.push(create(
            "deformed positions",
            w::BufferUsages::STORAGE | w::BufferUsages::COPY_SRC,
        ));
        let output = create(
            "position readback",
            w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
        );
        let entries = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| w::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect::<Vec<_>>();
        let group = device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("pose"),
            layout: &self.layout,
            entries: &entries,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&buffers[5], 0, &output, 0, size);
        let index = renderer.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::sync_channel(1);
        output.slice(..).map_async(w::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device.poll(w::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(20)),
        })?;
        rx.recv_timeout(Duration::from_secs(2))
            .context("E_SKIN_COMPUTE: readback timeout")??;
        let mapped = output.slice(..).get_mapped_range()?;
        let values = bytemuck::try_cast_slice::<u8, [f32; 4]>(&mapped)
            .map_err(|_| anyhow::anyhow!("E_SKIN_COMPUTE: misaligned readback"))?
            .to_vec();
        drop(mapped);
        output.unmap();
        ensure!(
            values.iter().all(|p| p[3] == 1.0),
            "E_SKIN_COMPUTE: missing position"
        );
        Ok(values)
    }
}

pub(super) struct Inputs {
    vertices: Vec<Vertex>,
    morphs: Vec<[f32; 4]>,
    sets: Vec<Set>,
    joints: Vec<MatrixLink>,
    nodes: Vec<MatrixLink>,
    limit: usize,
}

impl Inputs {
    pub fn new(device: &w::Device, nodes: &[Node]) -> Result<Self> {
        let limits = device.limits();
        let limit = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size) as usize;
        ensure!(
            std::mem::size_of::<MatrixLink>() * nodes.len() <= limit,
            "E_LIMIT: pose nodes"
        );
        let nodes = nodes
            .iter()
            .map(|n| {
                let matrix = Mat4::from_scale_rotation_translation(
                    n.scale.into(),
                    Quat::from_array(n.rotation).normalize(),
                    n.translation.into(),
                );
                MatrixLink::new(
                    matrix.to_cols_array(),
                    n.parent.map_or(u32::MAX, |i| i as u32),
                )
            })
            .collect();
        // One unused element keeps the storage binding valid for pure skinning.
        Ok(Self {
            nodes,
            vertices: vec![],
            morphs: vec![[0.; 4]],
            sets: vec![],
            joints: vec![],
            limit,
        })
    }
    pub fn add(
        &mut self,
        p: &Primitive,
        node: usize,
        weights: &[f32],
        skin: Option<&ronin_asset::Skin>,
    ) -> Result<std::ops::Range<usize>> {
        let start = self.vertices.len();
        let count = p.positions.len();
        let morph_count = p.morphs.len();
        let set_count = p.influences.len().max(1);
        let joint_count = skin.map_or(1, |s| s.joints.len());
        ensure!(
            start + count <= self.limit / size_of::<Vertex>()
                && self.joints.len() + joint_count <= self.limit / size_of::<MatrixLink>()
                && self.morphs.len() + count * morph_count <= self.limit / 16
                && self.sets.len() + count * set_count <= self.limit / size_of::<Set>(),
            "E_LIMIT: skinning storage"
        );
        let first = self.joints.len() as u32;
        let identity = Mat4::IDENTITY.to_cols_array();
        if let Some(skin) = skin {
            for (i, &joint) in skin.joints.iter().enumerate() {
                let inverse = skin
                    .inverse_bind_matrices
                    .get(i)
                    .copied()
                    .unwrap_or(identity);
                self.joints.push(MatrixLink::new(inverse, joint as u32));
            }
        } else {
            self.joints.push(MatrixLink::new(identity, node as u32));
        }
        for (i, &[x, y, z]) in p.positions.iter().enumerate() {
            let morph_start = self.morphs.len() as u32;
            for (j, morph) in p.morphs.iter().enumerate() {
                let [x, y, z] = morph.positions.get(i).copied().unwrap_or_default();
                self.morphs
                    .push([x, y, z, weights.get(j).copied().unwrap_or_default()]);
            }
            let set_start = self.sets.len() as u32;
            if skin.is_none() {
                self.sets.push(Set {
                    indices: [first; 4],
                    weights: [1., 0., 0., 0.],
                });
            } else {
                for group in &p.influences {
                    self.sets.push(Set {
                        indices: group.joints[i].map(|j| first + u32::from(j)),
                        weights: group.weights[i],
                    });
                }
            }
            self.vertices.push(Vertex {
                base: [x, y, z, 1.],
                ranges: [
                    morph_start,
                    self.morphs.len() as u32,
                    set_start,
                    self.sets.len() as u32,
                ],
            });
        }
        Ok(start..self.vertices.len())
    }
}
