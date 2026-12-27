use super::{InstanceData, Vertex};
use wgpu::*;

pub(super) const COLOR: TextureFormat = TextureFormat::Rgba8UnormSrgb;
pub(super) const IDS: TextureFormat = TextureFormat::R32Uint;
pub(super) const DEPTH: TextureFormat = TextureFormat::Depth32Float;
pub(super) const SHADOW_SIZE: u32 = 2048;

pub(super) struct Pipelines {
    pub globals: BindGroupLayout,
    pub material: BindGroupLayout,
    pub shadow_map: BindGroupLayout,
    pub sky: RenderPipeline,
    pub lit: RenderPipeline,
    pub shadow: RenderPipeline,
}

fn layout(
    device: &Device,
    name: &str,
    stages: ShaderStages,
    types: &[BindingType],
) -> BindGroupLayout {
    let entries = types
        .iter()
        .enumerate()
        .map(|(i, ty)| BindGroupLayoutEntry {
            binding: i as u32,
            visibility: stages,
            ty: *ty,
            count: None,
        })
        .collect::<Vec<_>>();
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(name),
        entries: &entries,
    })
}

fn inputs() -> [Option<VertexBufferLayout<'static>>; 2] {
    const V: [VertexAttribute; 4] =
        vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4,3=>Float32x2];
    const I: [VertexAttribute; 8] = vertex_attr_array![
        4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,
        8=>Float32x4,9=>Float32x4,10=>Float32x4,11=>Uint32
    ];
    [
        Some(VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: &V,
        }),
        Some(VertexBufferLayout {
            array_stride: size_of::<InstanceData>() as u64,
            step_mode: VertexStepMode::Instance,
            attributes: &I,
        }),
    ]
}

impl Pipelines {
    pub fn new(device: &Device) -> Self {
        let uniform = BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let texture = |sample_type| BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let globals = layout(
            device,
            "camera and sun",
            ShaderStages::VERTEX_FRAGMENT,
            &[uniform],
        );
        let mut slots = vec![uniform];
        for _ in 0..5 {
            slots.push(texture(TextureSampleType::Float { filterable: true }));
            slots.push(BindingType::Sampler(SamplerBindingType::Filtering));
        }
        let material = layout(device, "metallic-roughness", ShaderStages::FRAGMENT, &slots);
        let shadow_map = layout(
            device,
            "sun depth",
            ShaderStages::FRAGMENT,
            &[
                texture(TextureSampleType::Depth),
                BindingType::Sampler(SamplerBindingType::Comparison),
            ],
        );
        let shader = device.create_shader_module(include_wgsl!("scene.wgsl"));
        let groups = [Some(&globals), Some(&material), Some(&shadow_map)];
        let create = |vs, fs, sky: bool, shadow: bool| {
            let label = Some(fs);
            let bind_group_layouts = &groups[..if shadow {
                2
            } else if sky {
                1
            } else {
                3
            }];
            let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label,
                bind_group_layouts,
                immediate_size: 0,
            });
            let targets = [
                Some(ColorTargetState {
                    format: COLOR,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                }),
                Some(ColorTargetState {
                    format: IDS,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                }),
            ];
            let buffers = inputs();
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label,
                layout: Some(&layout),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: if sky { &[] } else { &buffers },
                },
                primitive: PrimitiveState::default(),
                depth_stencil: Some(DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!sky),
                    depth_compare: Some(if sky {
                        CompareFunction::LessEqual
                    } else {
                        CompareFunction::Less
                    }),
                    stencil: Default::default(),
                    bias: if shadow {
                        DepthBiasState {
                            constant: 2,
                            slope_scale: 1.5,
                            clamp: 0.,
                        }
                    } else {
                        Default::default()
                    },
                }),
                multisample: Default::default(),
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: if shadow { &[] } else { &targets },
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sky = create("sky_vertex", "sky_fragment", true, false);
        let lit = create("lit_vertex", "lit_fragment", false, false);
        let shadow = create("shadow_vertex", "shadow_fragment", false, true);
        Self {
            globals,
            material,
            shadow_map,
            sky,
            lit,
            shadow,
        }
    }
}

pub(super) struct Target {
    pub texture: Texture,
    pub view: TextureView,
}
impl Target {
    pub fn new(
        device: &Device,
        label: &str,
        width: u32,
        height: u32,
        format: TextureFormat,
        usage: TextureUsages,
    ) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Self { texture, view }
    }
    pub fn depth(&self) -> RenderPassDepthStencilAttachment<'_> {
        RenderPassDepthStencilAttachment {
            view: &self.view,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(1.),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        }
    }
    pub fn color(&self) -> Option<RenderPassColorAttachment<'_>> {
        Some(RenderPassColorAttachment {
            view: &self.view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(Color::TRANSPARENT),
                store: StoreOp::Store,
            },
        })
    }
}

pub(super) fn targets(device: &Device, width: u32, height: u32) -> [Target; 3] {
    let copy = TextureUsages::COPY_SRC;
    [
        Target::new(
            device,
            "lit color",
            width,
            height,
            COLOR,
            copy | TextureUsages::TEXTURE_BINDING,
        ),
        Target::new(device, "object ID", width, height, IDS, copy),
        Target::new(device, "camera depth", width, height, DEPTH, copy),
    ]
}
