//! Portable, unposed scene data. Metres, right-handed, +Y up, column vectors,
//! local T * R * S, rotations in xyzw order. No editor or file format API.
mod animation;
pub mod collision;
mod distribution;
pub use distribution::*;
pub mod pbr;
pub use animation::*;

use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AssetBundle {
    pub version: u32,
    pub revision: String,
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skins: Vec<Skin>,
    #[serde(default)]
    pub lods: Vec<Level>,
    #[serde(default)]
    pub colliders: Vec<collision::Collider>,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

impl Default for AssetBundle {
    fn default() -> Self {
        Self {
            version: VERSION,
            revision: String::new(),
            nodes: vec![],
            meshes: vec![],
            materials: vec![],
            clips: vec![],
            skins: vec![],
            lods: vec![],
            colliders: vec![],
            diagnostics: vec![],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Node {
    pub id: String,
    pub parent: Option<usize>,
    pub mesh: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<usize>,
    /// Initial morph weights per instance. Omitted weights mean zero.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weights: Vec<f32>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Node {
    fn default() -> Self {
        Self {
            id: String::new(),
            parent: None,
            mesh: None,
            skin: None,
            weights: vec![],
            translation: [0.; 3],
            rotation: [0., 0., 0., 1.],
            scale: [1.; 3],
        }
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Mesh {
    pub id: String,
    pub primitives: Vec<Primitive>,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Primitive {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Additional contiguous texture coordinate sets starting at TEXCOORD_1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_uvs: Vec<Vec<[f32; 2]>>,
    pub tangents: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub material: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub influences: Vec<Influences>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub morphs: Vec<Morph>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Material {
    pub id: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    #[serde(default, skip_serializing_if = "pbr::Surface::is_default")]
    pub surface: pbr::Surface,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            id: String::new(),
            base_color: [1.; 4],
            metallic: 0.,
            roughness: 1.,
            surface: Default::default(),
        }
    }
}

/// Rest-pose bounds. Primitive and mesh bounds use local space. Node bounds
/// include the complete parent transform and only that node's own geometry.
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    fn extend(&mut self, p: [f32; 3]) -> Result<()> {
        for (i, x) in p.into_iter().enumerate() {
            ensure!(x.is_finite(), "E_BOUNDS: non-representable position");
            self.min[i] = self.min[i].min(x);
            self.max[i] = self.max[i].max(x);
        }
        Ok(())
    }

    fn transformed(self, m: DMat4) -> Result<Self> {
        let mut result = Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        };
        for x in [self.min[0], self.max[0]] {
            for y in [self.min[1], self.max[1]] {
                for z in [self.min[2], self.max[2]] {
                    let p = m.transform_point3(DVec3::from_array([x, y, z].map(f64::from)));
                    result.extend(p.as_vec3().to_array())?;
                }
            }
        }
        Ok(result)
    }
}

impl Primitive {
    pub fn uv_set(&self, set: u32) -> Option<&[[f32; 2]]> {
        if set == 0 {
            (!self.uvs.is_empty()).then_some(self.uvs.as_slice())
        } else {
            self.extra_uvs.get((set - 1) as usize).map(Vec::as_slice)
        }
    }

    pub fn bounds(&self) -> Result<Bounds> {
        let first = *self.positions.first().context("E_MESH: no positions")?;
        let mut bounds = Bounds {
            min: first,
            max: first,
        };
        for &p in &self.positions {
            bounds.extend(p)?;
        }
        Ok(bounds)
    }

    fn validate(&self, material_count: usize) -> Result<usize> {
        let n = self.positions.len();
        ensure!(
            n > 0
                && [self.normals.len(), self.uvs.len(), self.tangents.len()]
                    .into_iter()
                    .all(|len| len == 0 || len == n),
            "E_MESH: attribute counts"
        );
        ensure!(
            self.material.is_none_or(|id| id < material_count),
            "E_REFERENCE: material"
        );
        ensure!(
            self.indices.iter().all(|&i| (i as usize) < n),
            "E_REFERENCE: vertex index"
        );
        let count = if self.indices.is_empty() {
            n
        } else {
            self.indices.len()
        };
        ensure!(count.is_multiple_of(3), "E_MESH: incomplete triangle");
        let unit = |v: [f32; 3]| (v.into_iter().map(|x| x * x).sum::<f32>() - 1.).abs() <= 1e-4;
        ensure!(
            self.normals.iter().copied().all(unit),
            "E_MESH: invalid normal"
        );
        ensure!(
            (self.extra_uvs.is_empty() || !self.uvs.is_empty())
                && self.extra_uvs.iter().all(|set| set.len() == n)
                && std::iter::once(&self.uvs)
                    .chain(&self.extra_uvs)
                    .flatten()
                    .flatten()
                    .all(|v| v.is_finite()),
            "E_MESH: invalid UV"
        );
        ensure!(
            self.tangents.is_empty()
                || !self.normals.is_empty()
                    && self
                        .tangents
                        .iter()
                        .all(|&[x, y, z, w]| unit([x, y, z]) && w.abs() == 1.),
            "E_MESH: invalid tangent"
        );
        Ok(count / 3)
    }
}

impl Mesh {
    pub fn bounds(&self) -> Result<Bounds> {
        let mut primitives = self.primitives.iter();
        let mut result = primitives.next().context("E_MESH: empty mesh")?.bounds()?;
        for primitive in primitives {
            let b = primitive.bounds()?;
            result.extend(b.min)?;
            result.extend(b.max)?;
        }
        Ok(result)
    }
}

fn unique<'a>(ids: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        ensure!(
            !id.is_empty() && seen.insert(id),
            "E_ID: empty or repeated identifier"
        );
    }
    Ok(())
}

impl AssetBundle {
    pub fn validate(&self) -> Result<()> {
        self.node_bounds().map(|_| ())
    }

    /// Conservative world-space rest AABBs, by node index. Group nodes without
    /// their own mesh yield None. Resources are validated once per mesh.
    pub fn node_bounds(&self) -> Result<Vec<Option<Bounds>>> {
        ensure!(
            self.version == VERSION,
            "E_VERSION: unsupported asset version"
        );
        ensure!(self.nodes.len() <= 100_000, "E_LIMIT: node count");
        unique(self.nodes.iter().map(|n| &n.id))?;
        unique(self.meshes.iter().map(|m| &m.id))?;
        unique(self.materials.iter().map(|m| &m.id))?;
        for m in &self.materials {
            m.surface.validate()?;
            ensure!(
                m.base_color
                    .iter()
                    .chain([&m.metallic, &m.roughness])
                    .all(|x| (0.0..=1.0).contains(x)),
                "E_MATERIAL: invalid PBR factor"
            );
        }
        let mut remaining = 5_000_000usize;
        for p in self.meshes.iter().flat_map(|m| &m.primitives) {
            remaining = remaining
                .checked_sub(p.validate(self.materials.len())?)
                .context("E_LIMIT: triangles")?;
            if let Some(material) = p.material {
                for slot in self.materials[material].surface.slots() {
                    ensure!(
                        p.uv_set(slot.tex_coord).is_some(),
                        "E_REFERENCE: material needs TEXCOORD_{}",
                        slot.tex_coord
                    );
                }
            }
        }
        let meshes = self
            .meshes
            .iter()
            .map(Mesh::bounds)
            .collect::<Result<Vec<_>>>()?;
        let world = self.pose_matrices(&self.nodes)?;
        self.validate_motion()?;
        self.validate_distribution()?;
        let mut result = vec![None; self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            let Some(mesh) = node.mesh else { continue };
            let bounds = meshes.get(mesh).context("E_REFERENCE: mesh")?;
            if node.skin.is_none() && node.weights.is_empty() {
                result[i] = Some(bounds.transformed(world[i])?);
            } else {
                let mut posed = Bounds {
                    min: [f32::INFINITY; 3],
                    max: [f32::NEG_INFINITY; 3],
                };
                for p in &self.meshes[mesh].primitives {
                    self.visit_positions(&world, i, node, p, |position| posed.extend(position))?;
                }
                result[i] = Some(posed);
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_trs_and_invalid_references() {
        let mut b = AssetBundle::default();
        let node = Node {
            id: "root".into(),
            ..Default::default()
        };
        assert_eq!(node.scale, [1.; 3]);
        assert_eq!(node.rotation, [0., 0., 0., 1.]);
        b.nodes.push(node);
        b.validate().unwrap();
        b.nodes[0].parent = Some(0);
        assert!(b.validate().is_err());
        b.nodes[0].parent = None;
        b.nodes[0].mesh = Some(0);
        assert!(b.validate().is_err());
        b.nodes[0].mesh = None;
        b.nodes[0].translation[2] = f32::NAN;
        assert!(b.validate().is_err());
    }
}
