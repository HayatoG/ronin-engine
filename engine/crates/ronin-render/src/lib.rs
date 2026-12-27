//! An extracted frame owns every CPU resource required for its presentation.
pub mod capture;
pub mod camera;
pub mod gpu;
pub mod extract;
pub use extract::Extractor;
pub use gpu::Renderer;
pub use capture::{Capture,Pending};
use glam::{Mat4, Vec3};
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
    pub fn offscreen()->anyhow::Result<Self>{
        anyhow::ensure!(!wgpu::Instance::enabled_backend_features().is_empty(),"E_NO_RENDER_ADAPTER: no backend");
        Self::new(&wgpu::Instance::default(),None)
    }
}
