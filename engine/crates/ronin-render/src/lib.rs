//! An extracted frame owns every CPU resource required for its presentation.
pub mod camera;
pub mod capture;
pub mod extract;
pub mod gpu;
pub mod images;
pub mod skinning;
pub mod spatial;
pub use capture::{Capture, Pending};
pub use extract::Extractor;
use glam::{Mat4, Vec3};
pub use gpu::Renderer;
use std::{collections::BTreeMap, sync::Arc};

#[repr(C)]
#[derive(Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
}
#[derive(Debug, Clone)]
pub struct Geometry {
    pub key: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
#[derive(Debug, Clone, Copy)]
pub struct Instance {
    pub model: Mat4,
    pub id: u32,
}
#[derive(Debug, Clone)]
pub struct Batch {
    pub geometry: Arc<Geometry>,
    pub material: Arc<ronin_asset::Material>,
    pub instances: Vec<Instance>,
}
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub target: Vec3,
    pub orthographic: bool,
}
#[derive(Debug, Clone)]
pub struct Frame {
    /// Optional cached desktop UI, composed in linear space after the ID pass.
    pub overlay: Option<Arc<image::RgbaImage>>,
    pub tick: u64,
    pub camera: Camera,
    pub ids: BTreeMap<u32, String>,
    pub batches: Vec<Batch>,
    /// Direction from a point toward the sun.
    pub sun: Vec3,
    pub light_color: Vec3,
    pub shadows: bool,
    pub culled: usize,
}

impl Renderer {
    pub fn offscreen() -> anyhow::Result<Self> {
        Self::offscreen_with(wgpu::Backends::all())
    }
    pub fn offscreen_with(backends: wgpu::Backends) -> anyhow::Result<Self> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends & wgpu::Instance::enabled_backend_features();
        anyhow::ensure!(
            !descriptor.backends.is_empty(),
            "E_NO_RENDER_ADAPTER: no compiled backend selected"
        );
        Self::new(&wgpu::Instance::new(descriptor), None)
    }
    pub fn recover_offscreen(&mut self) -> anyhow::Result<()> {
        self.recover(&wgpu::Instance::default(), None)
    }
}

#[test]
fn no_backend_is_an_explicit_error() {
    let Err(error) = Renderer::offscreen_with(wgpu::Backends::empty()) else {
        panic!("empty mask must fail")
    };
    assert!(error.to_string().starts_with("E_NO_RENDER_ADAPTER"));
}
