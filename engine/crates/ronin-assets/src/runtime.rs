//! Prepared CPU resources. Vertex and index arrays remain in the shared
//! AssetBundle. A protected level points at the same buffer as level zero.
use crate::{AssetId, AssetSource, PreparedAsset};
use anyhow::{Context, Result, ensure};
use glam::{DMat3, DMat4, DVec3};
use ronin_asset::{AssetBundle, Bounds, Mesh, collision::Shape};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub struct RuntimeSource<'a> {
    pub glb: &'a [u8],
    pub manifest: &'a [u8],
}

impl AssetSource for RuntimeSource<'_> {
    fn prepare(&self, asset_id: AssetId) -> Result<PreparedAsset> {
        // Keep validation and error codes in the Forge contract reader.
        let bundle = ronin_asset_io::load(self.glb, self.manifest)?;
        PreparedAsset::new(asset_id, bundle)
    }
}

/// One descriptor per primitive. An empty index array selects a direct
/// vertex draw. All attributes, weights and morph streams stay on the mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuDraw {
    pub bounds: Bounds,
    pub vertices: usize,
    pub indices: usize,
    pub material: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CpuMesh {
    pub mesh: usize,
    pub level: u8,
    pub draws: Vec<CpuDraw>,
    alternative: Option<usize>,
}
impl CpuMesh {
    fn prepare(mesh: usize, level: u8, alternative: Option<usize>, data: &Mesh) -> Result<Self> {
        let mut draws = Vec::with_capacity(data.primitives.len());
        for primitive in &data.primitives {
            draws.push(CpuDraw {
                bounds: primitive.bounds()?,
                vertices: primitive.positions.len(),
                indices: primitive.indices.len(),
                material: primitive.material,
            });
        }
        Ok(Self {
            mesh,
            level,
            draws,
            alternative,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CpuCollider {
    /// Stable only within this prepared revision.
    pub node: usize,
    /// World AABB in the asset's reference pose, before instance placement.
    pub rest_bounds: Bounds,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CpuAssets {
    /// Column-major world matrices in bundle node order.
    pub rest_world: Vec<[f32; 16]>,
    pub buffers: Vec<CpuMesh>,
    /// Mesh and level to a physical buffer. Reused levels share a value.
    pub levels: BTreeMap<(usize, u8), usize>,
    /// Same order as AssetBundle::colliders, independently of node order.
    pub colliders: Vec<CpuCollider>,
    pub collider_by_node: Vec<Option<usize>>,
}

impl CpuAssets {
    /// Called by PreparedAsset::new after validation of the entire candidate.
    pub(crate) fn prepare(bundle: &AssetBundle) -> Result<Self> {
        let rest_world = bundle.world_matrices(&bundle.nodes)?;
        let mut buffers = Vec::with_capacity(bundle.meshes.len());
        let mut levels = BTreeMap::new();
        for (mesh, base) in bundle.meshes.iter().enumerate() {
            levels.insert((mesh, 0), mesh);
            buffers.push(CpuMesh::prepare(mesh, 0, None, base)?);
        }
        for (i, level) in bundle.lods.iter().enumerate() {
            let id = if let Some(data) = &level.geometry {
                let id = buffers.len();
                buffers.push(CpuMesh::prepare(level.mesh, level.level, Some(i), data)?);
                id
            } else {
                level.mesh
            };
            levels.insert((level.mesh, level.level), id);
        }
        let mut colliders = Vec::with_capacity(bundle.colliders.len());
        let mut collider_by_node = vec![None; bundle.nodes.len()];
        for (i, c) in bundle.colliders.iter().enumerate() {
            let matrix = rest_world
                .get(c.node)
                .context("E_REFERENCE: collider node")?;
            let rest_bounds = world_bounds(&c.shape, matrix)
                .with_context(|| format!("E_BOUNDS: collider {i} on node {}", c.node))?;
            colliders.push(CpuCollider {
                node: c.node,
                rest_bounds,
            });
            collider_by_node[c.node] = Some(i);
        }
        Ok(Self {
            rest_world,
            buffers,
            levels,
            colliders,
            collider_by_node,
        })
    }

    pub fn buffer(&self, mesh: usize, level: u8) -> Result<&CpuMesh> {
        self.levels
            .get(&(mesh, level))
            .and_then(|&i| self.buffers.get(i))
            .with_context(|| format!("E_REFERENCE: mesh {mesh}, level {level}"))
    }
}

impl PreparedAsset {
    /// Borrow the decoded streams associated with a prepared draw list.
    pub fn cpu_mesh(&self, mesh: usize, level: u8) -> Result<&Mesh> {
        let buffer = self.cpu.buffer(mesh, level)?;
        match buffer.alternative {
            Some(i) => self.bundle.lods.get(i).and_then(|l| l.geometry.as_ref()),
            None => self.bundle.meshes.get(buffer.mesh),
        }
        .context("E_REFERENCE: missing prepared geometry")
    }
}

/// Axis projections of the affine image of a box, sphere, segment swept by
/// a sphere, or convex hull. Row lengths account for nonuniform scale and shear.
fn world_bounds(shape: &Shape, columns: &[f32; 16]) -> Result<Bounds> {
    let world = DMat4::from_cols_array(&columns.map(f64::from));
    let linear = DMat3::from_mat4(world);
    let point = |p: [f32; 3]| world.transform_point3(DVec3::from_array(p.map(f64::from)));
    let sphere = |radius: f32| {
        DVec3::from_array(std::array::from_fn(|axis| {
            linear.row(axis).length() * f64::from(radius)
        }))
    };
    let centered = |center: [f32; 3], extents: DVec3| {
        let center = point(center);
        (center - extents, center + extents)
    };
    let (lo, hi) = match shape {
        Shape::Box {
            center,
            half_extents,
        } => {
            let [x, y, z] = half_extents.map(f64::from);
            centered(
                *center,
                linear.x_axis.abs() * x + linear.y_axis.abs() * y + linear.z_axis.abs() * z,
            )
        }
        Shape::Sphere { center, radius } => centered(*center, sphere(*radius)),
        Shape::Capsule {
            center,
            radius,
            half_height,
        } => centered(
            *center,
            sphere(*radius) + linear.y_axis.abs() * f64::from(*half_height),
        ),
        Shape::Convex { points } => {
            let mut lo = DVec3::splat(f64::INFINITY);
            let mut hi = -lo;
            for &v in points.iter() {
                let p = point(v);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            (lo, hi)
        }
    };
    let (min, max) = (lo.as_vec3(), hi.as_vec3());
    ensure!(
        min.is_finite() && max.is_finite(),
        "non-representable CPU bounds"
    );
    Ok(Bounds {
        min: min.to_array(),
        max: max.to_array(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ronin_asset::{Level, Manifest, Node, Primitive};
    use std::{ptr, sync::Arc};

    macro_rules! example {
        ($name:literal) => {
            RuntimeSource {
                glb: include_bytes!(concat!("../../../../examples/game/", $name, "/model.glb")),
                manifest: include_bytes!(concat!(
                    "../../../../examples/game/",
                    $name,
                    "/model.ronin.json"
                )),
            }
        };
    }

    #[test]
    fn reference_packages_retain_shared_draws_and_colliders() -> Result<()> {
        for (name, source) in [
            ("chest", example!("chest")),
            ("door", example!("door")),
            ("narrow", example!("narrow")),
            ("hero", example!("hero")),
        ] {
            let prepared = source.prepare(AssetId::from(name))?;
            let b = &prepared.bundle;
            let cpu = &prepared.cpu;
            assert_eq!(**b, ronin_asset_io::load(source.glb, source.manifest)?);
            assert_eq!(prepared.asset_id.0, name);
            assert_eq!(prepared.revision.0, b.revision);
            assert_eq!(cpu.rest_world, b.world_matrices(&b.nodes)?);
            assert_eq!(cpu.buffers.len(), b.meshes.len());
            assert_eq!(cpu.levels.len(), b.lods.len());
            assert_eq!(cpu.colliders.len(), b.colliders.len());
            for (i, node) in b.nodes.iter().enumerate() {
                assert_eq!(prepared.bindings[&*node.id], i);
                assert_eq!(
                    cpu.collider_by_node[i],
                    b.colliders.iter().position(|c| c.node == i)
                );
            }
            for level in &b.lods {
                let mesh = prepared.cpu_mesh(level.mesh, level.level)?;
                assert!(ptr::eq(mesh, b.level_mesh(level.mesh, level.level)?));
                let buffer = cpu.buffer(level.mesh, level.level)?;
                assert!(ptr::eq(buffer, cpu.buffer(level.mesh, 0)?));
                for (draw, p) in buffer.draws.iter().zip(&mesh.primitives) {
                    assert_eq!(draw.bounds, p.bounds()?);
                    assert_eq!(draw.vertices, p.positions.len());
                    assert_eq!(draw.indices, p.indices.len());
                    assert_eq!(draw.material, p.material);
                }
            }
            let second = prepared.clone();
            assert!(Arc::ptr_eq(cpu, &second.cpu));
            assert!(Arc::ptr_eq(b, &second.bundle));
        }
        Ok(())
    }

    #[test]
    fn hero_is_independent_of_input_lifetime_and_keeps_its_pose_and_texture() -> Result<()> {
        let src = example!("hero");
        let actor = {
            let bytes = src.glb.to_vec();
            let manifest = src.manifest.to_vec();
            RuntimeSource {
                glb: &bytes,
                manifest: &manifest,
            }
            .prepare("actor".into())?
        };
        let body = actor.bindings["Body"];
        let b = &actor.bundle;
        let shell = b.nodes[actor.bindings["Helmet"]].mesh.unwrap();
        assert_eq!(b.nodes[actor.bindings["Spare"]].mesh, Some(shell));
        let slot = b.materials[0].surface.base_color_texture.as_ref().unwrap();
        assert!(slot.image.bytes.starts_with(b"\x89PNG"));
        let positions = b.deformed_positions(&b.sample(0, 1.)?, body, 0)?;
        for (x, expected) in positions[0].iter().zip([0.02, 1.6, -0.1]) {
            assert!((x - expected).abs() < 1e-5);
        }
        Ok(())
    }

    #[test]
    fn bad_pair_and_profile_leave_prepared_asset_usable() -> Result<()> {
        let door = example!("door");
        let chest = example!("chest");
        let active = chest.prepare("building".into())?;
        let before = active.bundle.sample(0, 0.6)?;
        let bad = RuntimeSource {
            glb: door.glb,
            manifest: chest.manifest,
        };
        assert!(
            bad.prepare("building".into())
                .unwrap_err()
                .to_string()
                .starts_with("E_INTEGRITY")
        );
        let hero = example!("hero");
        let bundle = ronin_asset_io::load(hero.glb, hero.manifest)?;
        let wrong = ronin_asset_io::encode_manifest(&bundle, "game-static", hero.glb)?;
        let bad = RuntimeSource {
            manifest: &wrong,
            ..hero
        };
        assert!(
            bad.prepare("building".into())
                .unwrap_err()
                .to_string()
                .starts_with("E_PROFILE")
        );
        let mut damaged = chest.glb.to_vec();
        damaged[100] ^= 1;
        assert!(
            RuntimeSource {
                glb: &damaged,
                ..chest
            }
            .prepare("building".into())
            .is_err()
        );
        assert_eq!(active.bundle.sample(0, 0.6)?, before);
        assert_eq!(active.revision.0, active.bundle.revision);
        Ok(())
    }

    #[test]
    fn semantic_errors_are_diagnosed_after_byte_checks() -> Result<()> {
        let src = example!("hero");
        let reject = |expected: &str, change: fn(&mut Manifest)| -> Result<()> {
            let mut manifest: Manifest = serde_json::from_slice(src.manifest)?;
            change(&mut manifest);
            // Keep integrity valid so the reader must inspect the bindings.
            manifest.integrity.clear();
            manifest.integrity = blake3::hash(&serde_json::to_vec(&manifest)?)
                .to_hex()
                .to_string();
            let data = serde_json::to_vec(&manifest)?;
            let err = RuntimeSource {
                manifest: &data,
                ..src
            }
            .prepare("hero".into())
            .unwrap_err();
            assert!(err.to_string().starts_with(expected), "{err:#}");
            Ok(())
        };
        reject("E_VERSION", |m| m.version += 1)?;
        reject("E_REVISION_CONFLICT", |m| m.revision.push('x'))?;
        reject("E_EXTERNAL_UNSUPPORTED", |m| m.file = "../other.glb".into())?;
        reject("E_REFERENCE", |m| m.nodes.clear())?;
        reject("E_REFERENCE", |m| m.colliders[0].node = usize::MAX)?;
        reject("E_LOD", |m| m.lods[0].triangles += 1)
    }

    #[test]
    fn unindexed_mesh_without_bake_data_and_distinct_reduced_geometry() -> Result<()> {
        let mut model = AssetBundle {
            revision: "local".into(),
            nodes: vec![Node {
                id: "panel".into(),
                mesh: Some(0),
                ..Default::default()
            }],
            meshes: vec![Mesh {
                id: "shared".into(),
                primitives: vec![Primitive {
                    positions: vec![
                        [0., 0., 0.],
                        [1., 0., 0.],
                        [0., 1., 0.],
                        [1., 0., 0.],
                        [1., 1., 0.],
                        [0., 1., 0.],
                    ],
                    ..Default::default()
                }],
            }],
            ..Default::default()
        };
        let plain = PreparedAsset::new("panel".into(), model.clone())?;
        assert_eq!(plain.cpu.collider_by_node, [None]);
        assert!(plain.cpu.colliders.is_empty());
        assert_eq!(plain.cpu.buffer(0, 0)?.draws[0].indices, 0);
        assert_eq!(plain.cpu.buffer(0, 0)?.draws[0].vertices, 6);
        assert!(plain.cpu_mesh(0, 1).is_err());

        let mut reduced = model.meshes[0].clone();
        reduced.primitives[0].positions.truncate(3);
        model.lods = vec![
            Level {
                mesh: 0,
                level: 0,
                triangles: 2,
                ratio: 1.,
                geometry: None,
            },
            Level {
                mesh: 0,
                level: 1,
                triangles: 1,
                ratio: 0.5,
                geometry: Some(reduced),
            },
        ];
        let prepared = PreparedAsset::new("panel".into(), model)?;
        assert_eq!(prepared.cpu.buffers.len(), 2);
        assert_eq!(prepared.cpu_mesh(0, 0)?.triangles(), 2);
        assert_eq!(prepared.cpu_mesh(0, 1)?.triangles(), 1);
        assert!(ptr::eq(
            prepared.cpu_mesh(0, 1)?,
            prepared.bundle.lods[1].geometry.as_ref().unwrap()
        ));
        Ok(())
    }

    #[test]
    fn collider_bounds_follow_rotated_nonuniform_scale() -> Result<()> {
        // Analytic map (x,y,z) -> (3y+1, 2-2x, 4z+3).
        let matrix = [
            0., -2., 0., 0., 3., 0., 0., 0., 0., 0., 4., 0., 1., 2., 3., 1.,
        ];
        let center = [0.5, 1., -0.5];
        for (shape, min, max) in [
            (
                Shape::Box {
                    center,
                    half_extents: [0.5, 2., 1.],
                },
                [-2., 0., -3.],
                [10., 2., 5.],
            ),
            (
                Shape::Sphere {
                    center,
                    radius: 0.5,
                },
                [2.5, 0., -1.],
                [5.5, 2., 3.],
            ),
            (
                Shape::Capsule {
                    center,
                    radius: 0.5,
                    half_height: 0.25,
                },
                [1.75, 0., -1.],
                [6.25, 2., 3.],
            ),
            (
                Shape::Convex {
                    points: Arc::new([[0.; 3], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
                },
                [1., 0., 3.],
                [4., 2., 7.],
            ),
        ] {
            assert_eq!(world_bounds(&shape, &matrix)?, Bounds { min, max });
        }
        assert!(
            world_bounds(
                &Shape::Sphere {
                    center,
                    radius: f32::MAX
                },
                &matrix
            )
            .is_err()
        );
        Ok(())
    }
}
