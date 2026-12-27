//! Deliberately static OBJ interchange. Flatten instances with their world
//! matrices, reverse winding for reflections, and convert the V axis once.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use serde_json::{Value, json};
use std::{io::Write, path::Path};

pub fn obj(input: &Path, out: &Path) -> Result<Value> {
    let b = crate::bake::author(input)?;
    b.validate()?;
    ensure!(
        b.skins.is_empty() && b.clips.is_empty() && !b.meshes.iter().any(|m| m.deformable()),
        "E_PROFILE: OBJ requires static rigid geometry"
    );
    let matrices = b.world_matrices(&b.nodes)?;
    let mut data = Vec::new();
    writeln!(data, "# Ronin OBJ, metres, Y up")?;
    let (mut vertex, mut uv, mut normal, mut faces) = (1usize, 1usize, 1usize, 0usize);
    for (id, n) in b.nodes.iter().enumerate() {
        let Some(mesh) = n.mesh else { continue };
        crate::check_cancel()?;
        let world = Mat4::from_cols_array(&matrices[id]);
        let det = world.determinant();
        ensure!(
            det.is_finite() && det.abs() > 1e-12,
            "E_TRANSFORM: singular transform"
        );
        let normals = world.inverse().transpose();
        // Numeric names avoid interpreting line breaks and directives in IDs.
        writeln!(data, "o node_{id}")?;
        for (i, p) in b.meshes[mesh].primitives.iter().enumerate() {
            writeln!(data, "g prim_{id}_{i}")?;
            for pos in &p.positions {
                let v = world.transform_point3(Vec3::from_array(*pos));
                ensure!(v.is_finite(), "E_TRANSFORM: invalid position");
                writeln!(data, "v {} {} {}", v.x, v.y, v.z)?;
                ensure!(data.len() <= ronin_gltf::MAX_BYTES, "E_LIMIT: OBJ bytes");
            }
            for &[u, v] in &p.uvs {
                writeln!(data, "vt {u} {}", 1. - v)?;
                ensure!(data.len() <= ronin_gltf::MAX_BYTES, "E_LIMIT: OBJ bytes");
            }
            for v in &p.normals {
                let normal = normals
                    .transform_vector3((*v).into())
                    .try_normalize()
                    .context("E_TRANSFORM: invalid normal")?;
                writeln!(data, "vn {} {} {}", normal.x, normal.y, normal.z)?;
                ensure!(data.len() <= ronin_gltf::MAX_BYTES, "E_LIMIT: OBJ bytes");
            }
            let count = if p.indices.is_empty() {
                p.positions.len()
            } else {
                p.indices.len()
            };
            for k in (0..count).step_by(3) {
                let mut corners = [k, k + 1, k + 2];
                if det < 0. {
                    corners.swap(1, 2);
                }
                write!(data, "f")?;
                for j in corners {
                    let a = p.indices.get(j).map_or(j, |&v| v as usize);
                    write!(data, " {}", vertex + a)?;
                    if !p.uvs.is_empty() {
                        write!(data, "/{}", uv + a)?;
                    }
                    if !p.normals.is_empty() {
                        if p.uvs.is_empty() {
                            write!(data, "/")?;
                        }
                        write!(data, "/{}", normal + a)?;
                    }
                }
                writeln!(data)?;
                faces += 1;
                ensure!(
                    faces <= 5_000_000 && data.len() <= ronin_gltf::MAX_BYTES,
                    "E_LIMIT: OBJ output"
                );
            }
            vertex += p.positions.len();
            uv += p.uvs.len();
            normal += p.normals.len();
        }
    }
    ensure!(faces > 0, "E_MESH: no visible faces");
    crate::storage::publish(out, &data, false)?;
    Ok(
        json!({"revision":b.revision,"artifacts":[out],"hash":crate::hash(&data),
        "metrics":{"triangles":faces,"bytes":data.len()},"preserved":["world_positions","normals","uv0"],
        "losses":["pbr","textures","extra_uvs","tangents","node_ids","hierarchy","instancing","collision","lods"]}),
    )
}
