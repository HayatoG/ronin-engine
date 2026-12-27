//! Indexed geometry in a right-handed, Y-up metric space. Vertices only
//! identify positions. Each face owns its corner attributes at every seam.
use anyhow::{Context, Result, ensure};
use glam::{DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};

mod polygon;
mod primitives;
mod topology;
pub use polygon::triangulate;
pub use primitives::primitive;
pub use topology::{Adjacency, Diagnostics, Edge, edge};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub faces: Vec<Face>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Face {
    pub corners: Vec<Corner>,
    pub material: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corner {
    pub vertex: usize,
    pub uv: [f32; 2],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
}

impl Mesh {
    fn point(&self, i: usize) -> Result<DVec3> {
        let point = Vec3::from_array(*self.positions.get(i).context("E_INDEX: missing position")?);
        ensure!(point.is_finite(), "E_POSITION: non-finite");
        Ok(point.as_dvec3())
    }

    /// Create a planar face with local [0,1] texture coordinates and a
    /// right-handed tangent frame. Existing corners are never rewritten.
    pub fn face(&self, vertices: &[usize], material: &str) -> Result<Face> {
        let points = polygon::points(self, vertices.iter().copied())?;
        let normal = polygon::normal(&points)?;
        let t = (points[1] - points[0])
            .try_normalize()
            .context("E_DEGENERATE: first edge")?;
        let b = normal.cross(t).normalize();
        let t = b.cross(normal);
        let project = |p: DVec3| DVec2::new((p - points[0]).dot(t), (p - points[0]).dot(b));
        let mut lo = DVec2::ZERO;
        let mut hi = DVec2::ZERO;
        for &p in &points {
            lo = lo.min(project(p));
            hi = hi.max(project(p));
        }
        ensure!(hi.cmpgt(lo).all(), "E_DEGENERATE: no projected area");
        let corners = vertices
            .iter()
            .zip(&points)
            .map(|(&vertex, &p)| Corner {
                vertex,
                uv: ((project(p) - lo) / (hi - lo)).as_vec2().to_array(),
                normal: normal.as_vec3().to_array(),
                tangent: t.as_vec3().extend(1.).to_array(),
            })
            .collect();
        let face = Face {
            corners,
            material: material.into(),
        };
        if vertices.len() > 3 {
            triangulate(&face, self)?;
        }
        Ok(face)
    }
}

#[cfg(feature = "experimental-booleans")]
pub mod boolean;

pub mod clip;
pub mod region;
pub mod uv;
