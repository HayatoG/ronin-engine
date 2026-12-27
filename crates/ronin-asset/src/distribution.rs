//! A level references an existing mesh. The GLB carries the full resolution
//! only. A missing override reuses the base mesh and allocates no extra vertices.
use super::{AssetBundle, Mesh, collision::Collider};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub mesh: usize,
    pub level: u8,
    pub ratio: f32,
    pub triangles: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Mesh>,
}

impl Mesh {
    pub fn triangles(&self) -> usize {
        self.primitives.iter().map(|p|if p.indices.is_empty(){p.positions.len()}else{p.indices.len()}/3).sum()
    }
    pub fn deformable(&self) -> bool {
        self.primitives
            .iter()
            .any(|p| !p.morphs.is_empty() || !p.influences.is_empty())
    }
}

impl AssetBundle {
    pub fn level_mesh(&self, mesh: usize, level: u8) -> Result<&Mesh> {
        let alt = self
            .lods
            .iter()
            .find(|l| l.level == level && l.mesh == mesh);
        ensure!(level == 0 || alt.is_some(), "E_REFERENCE: LOD");
        alt.and_then(|l| l.geometry.as_ref())
            .or_else(|| self.meshes.get(mesh))
            .context("E_REFERENCE: LOD mesh")
    }
    pub(super) fn validate_distribution(&self) -> Result<()> {
        let mut nodes = BTreeSet::new();
        for c in &self.colliders {
            c.validate(self.nodes.len())?;
            ensure!(
                nodes.insert(c.node) && self.nodes[c.node].mesh.is_some(),
                "E_REFERENCE: collider target"
            );
        }
        ensure!(
            self.lods.len() <= self.meshes.len().saturating_mul(8),
            "E_LIMIT: LOD count"
        );
        let mut budget = 5_000_000usize;
        let mut next = BTreeMap::new();
        for l in &self.lods {
            let base = self.meshes.get(l.mesh).context("E_REFERENCE: LOD base")?;
            let last = next.entry(l.mesh).or_insert((0u8, 2.0f32));
            ensure!(
                l.level == last.0 && l.level < 8 && l.ratio > 0. && l.ratio < last.1,
                "E_LOD: level order"
            );
            if l.level == 0 {
                ensure!(
                    l.ratio == 1. && l.geometry.is_none(),
                    "E_LOD: invalid full resolution"
                );
            }
            *last = (l.level + 1, l.ratio);
            let m = l.geometry.as_ref().unwrap_or(base);
            ensure!(
                m.triangles() == l.triangles && l.triangles <= base.triangles(),
                "E_LOD: triangle count"
            );
            if l.geometry.is_some() {
                ensure!(
                    m.id == base.id
                        && !m.deformable()
                        && !base.deformable()
                        && m.primitives.len() == base.primitives.len(),
                    "E_LOD: invalid rigid alternative"
                );
                m.bounds()?;
                for (p, source) in m.primitives.iter().zip(&base.primitives) {
                    budget = budget
                        .checked_sub(p.validate(self.materials.len())?)
                        .context("E_LIMIT: LOD triangles")?;
                    ensure!(
                        p.material == source.material
                            && p.uvs.is_empty() == source.uvs.is_empty()
                            && p.extra_uvs.len() == source.extra_uvs.len()
                            && p.normals.is_empty() == source.normals.is_empty()
                            && p.tangents.is_empty() == source.tangents.is_empty(),
                        "E_LOD: attribute mismatch"
                    );
                }
            }
        }
        if !self.lods.is_empty() {
            ensure!(
                next.len() == self.meshes.len() && next.values().all(|v| v.0 == next[&0].0),
                "E_LOD: incomplete set"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub revision: String,
    pub profile: String,
    pub file: String,
    pub blake3: String,
    pub nodes: BTreeMap<String, usize>,
    pub meshes: BTreeMap<String, usize>,
    pub materials: BTreeMap<String, usize>,
    pub clips: BTreeMap<String, usize>,
    pub skins: BTreeMap<String, usize>,
    pub lods: Vec<Level>,
    pub colliders: Vec<Collider>,
    pub diagnostics: Vec<String>,
    pub dependencies: Vec<String>,
    pub integrity: String,
}

fn ids<'a>(values: impl Iterator<Item = &'a String>) -> BTreeMap<String, usize> {
    values.cloned().enumerate().map(|(i, id)| (id, i)).collect()
}

impl Manifest {
    pub fn new(b: &AssetBundle, profile: &str, digest: String) -> Self {
        Self {
            version: b.version,
            revision: b.revision.clone(),
            profile: profile.into(),
            file: "model.glb".into(),
            blake3: digest,
            nodes: ids(b.nodes.iter().map(|n| &n.id)),
            meshes: ids(b.meshes.iter().map(|n| &n.id)),
            materials: ids(b.materials.iter().map(|n| &n.id)),
            clips: ids(b.clips.iter().map(|n| &n.id)),
            skins: ids(b.skins.iter().map(|n| &n.id)),
            lods: b.lods.clone(),
            colliders: b.colliders.clone(),
            diagnostics: b.diagnostics.clone(),
            dependencies: vec![],
            integrity: String::new(),
        }
    }
    pub fn attach(self, b: &mut AssetBundle) -> Result<()> {
        ensure!(
            self.version == super::VERSION && b.version == self.version,
            "E_VERSION: manifest"
        );
        ensure!(
            !self.revision.is_empty() && self.revision == b.revision,
            "E_REVISION_CONFLICT: model and manifest"
        );
        ensure!(
            self.file == "model.glb" && self.dependencies.is_empty(),
            "E_EXTERNAL_UNSUPPORTED: model path"
        );
        ensure!(
            self.profile == "game-character"
                || self.profile == "game-static" && !b.meshes.iter().any(Mesh::deformable),
            "E_PROFILE: model"
        );
        ensure!(
            self.nodes == ids(b.nodes.iter().map(|n| &n.id))
                && self.meshes == ids(b.meshes.iter().map(|n| &n.id))
                && self.materials == ids(b.materials.iter().map(|n| &n.id))
                && self.clips == ids(b.clips.iter().map(|n| &n.id))
                && self.skins == ids(b.skins.iter().map(|n| &n.id)),
            "E_REFERENCE: manifest mapping"
        );
        ensure!(
            !self.lods.is_empty() || b.meshes.is_empty(),
            "E_LOD: absent levels"
        );
        let mut previous = (
            std::mem::replace(&mut b.lods, self.lods),
            std::mem::replace(&mut b.colliders, self.colliders),
            std::mem::replace(&mut b.diagnostics, self.diagnostics),
        );
        if let Err(err) = b.validate() {
            std::mem::swap(&mut b.lods, &mut previous.0);
            std::mem::swap(&mut b.colliders, &mut previous.1);
            std::mem::swap(&mut b.diagnostics, &mut previous.2);
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Node, Primitive, collision::Shape};

    fn sample() -> AssetBundle {
        let mut b = AssetBundle {
            revision: "rev_1".into(),
            ..Default::default()
        };
        b.meshes.push(Mesh {
            id: "m".into(),
            primitives: vec![Primitive {
                positions: vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]],
                ..Default::default()
            }],
        });
        b.nodes.push(Node {
            id: "n".into(),
            mesh: Some(0),
            ..Default::default()
        });
        b.colliders.push(Collider {
            node: 0,
            shape: Shape::Sphere {
                center: [0.; 3],
                radius: 1.,
            },
        });
        for (level, ratio) in [(0, 1.), (1, 0.5)] {
            b.lods.push(Level {
                mesh: 0,
                level,
                ratio,
                geometry: None,
                triangles: 1,
            });
        }
        b
    }

    #[test]
    fn validates_structural_integrity_independently_of_file_hashes() -> Result<()> {
        let original = sample();
        original.validate()?;
        let m = Manifest::new(&original, "game-static", "digest".into());
        for i in 0..9 {
            let mut copy = m.clone();
            match i {
                0 => copy.lods[1].triangles = 0,
                1 => copy.lods[1].mesh = 100,
                2 => {
                    copy.nodes.insert("n".into(), 2);
                }
                3 => copy.revision = "rev_wrong".into(),
                4 => copy.colliders[0].node = 8,
                5 => copy.lods[0].geometry = Some(original.meshes[0].clone()),
                6 => copy.lods[1].ratio = 2.,
                7 => copy.dependencies.push("../other".into()),
                _ => copy.version = 99,
            }
            let mut live = original.clone();
            assert!(copy.attach(&mut live).is_err());
            assert_eq!(original, live);
        }
        assert!(std::ptr::eq(
            original.level_mesh(0, 0)?,
            original.level_mesh(0, 1)?
        ));
        Ok(())
    }
}
