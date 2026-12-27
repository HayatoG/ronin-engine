//! Immutable, indexed geometry. Identity is based on the submitted buffers,
//! independent of material, instance pose, frame number and source revision.
use super::*;
use glam::{Mat3, Vec2};
use ronin_asset::Primitive;

pub(super) struct Deform<'a> {
    pub bundle: &'a AssetBundle,
    pub nodes: &'a [Node],
    pub matrices: &'a [[f32; 16]],
    pub node: usize,
    pub primitive: usize,
}

pub(super) fn build(p: &Primitive, uv_set: u32, pose: Option<Deform<'_>>) -> Result<Geometry> {
    let uv = p.uv_set(uv_set);
    ensure!(
        uv.is_some() || uv_set == 0,
        "E_REFERENCE: missing TEXCOORD_{uv_set}"
    );
    let mut vertices = (0..p.positions.len())
        .map(|i| Vertex {
            position: p.positions[i],
            normal: p.normals.get(i).copied().unwrap_or_default(),
            tangent: p.tangents.get(i).copied().unwrap_or([0., 0., 0., 1.]),
            uv: uv.map(|v| v[i]).unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    if let Some(pose) = pose {
        deform(&mut vertices, p, pose)?;
    }
    let mut indices = if p.indices.is_empty() {
        (0..u32::try_from(vertices.len())?).collect()
    } else {
        p.indices.clone()
    };
    if p.normals.is_empty() || p.tangents.is_empty() {
        // A missing glTF normal means flat shading. Split corners here so
        // UV seams and mirrored charts also get independent tangent frames.
        let mut corners = Vec::with_capacity(indices.len());
        for triangle in indices.as_chunks::<3>().0 {
            let mut face = [0, 1, 2].map(|i| vertices[triangle[i] as usize]);
            complete_face(&mut face, p.normals.is_empty());
            corners.extend(face);
        }
        vertices = corners;
        indices = (0..u32::try_from(vertices.len())?).collect();
    } else {
        for vertex in &mut vertices {
            let n = Vec3::from_array(vertex.normal)
                .try_normalize()
                .context("E_NORMAL: collapsed normal")?;
            let [x, y, z, w] = vertex.tangent;
            vertex.normal = n.to_array();
            vertex.tangent = orthogonal(n, Vec3::new(x, y, z)).extend(w).to_array();
        }
    }
    // Canonical zero avoids cache misses for equivalent mirrored coordinates.
    let floats: &mut [f32] = bytemuck::cast_slice_mut(&mut vertices);
    for value in floats {
        ensure!(value.is_finite(), "E_GEOMETRY: non-finite vertex");
        if *value == 0. {
            *value = 0.;
        }
    }
    let mut h = blake3::Hasher::new();
    h.update(b"ronin-render:vertex-v1");
    h.update(&(vertices.len() as u64).to_le_bytes());
    h.update(bytemuck::cast_slice(&vertices));
    h.update(bytemuck::cast_slice(&indices));
    Ok(Geometry {
        key: h.finalize().to_hex().to_string(),
        vertices,
        indices,
    })
}

fn deform(vertices: &mut [Vertex], p: &Primitive, pose: Deform<'_>) -> Result<()> {
    let node = &pose.nodes[pose.node];
    let mut palette = vec![];
    if let Some(skin) = node.skin {
        // The Forge reference applies all morphs before all joint influences.
        // Its positions are already in asset space, so model excludes node TRS.
        let positions = pose
            .bundle
            .deformed_positions(pose.nodes, pose.node, pose.primitive)?;
        for (v, position) in vertices.iter_mut().zip(positions) {
            v.position = position;
        }
        let skin = &pose.bundle.skins[skin];
        for (i, &joint) in skin.joints.iter().enumerate() {
            let bind = skin
                .inverse_bind_matrices
                .get(i)
                .map(Mat4::from_cols_array)
                .unwrap_or(Mat4::IDENTITY);
            palette.push(Mat3::from_mat4(
                Mat4::from_cols_array(&pose.matrices[joint]) * bind,
            ));
        }
    }
    for (i, v) in vertices.iter_mut().enumerate() {
        let mut pos = Vec3::from_array(v.position);
        let mut normal = Vec3::from_array(v.normal);
        let [x, y, z, mut sign] = v.tangent;
        let mut tangent = Vec3::new(x, y, z);
        for (target, &weight) in p.morphs.iter().zip(&node.weights) {
            if node.skin.is_none()
                && let Some(&dp) = target.positions.get(i)
            {
                pos += Vec3::from_array(dp) * weight;
            }
            if let Some(&dn) = target.normals.get(i) {
                normal += Vec3::from_array(dn) * weight;
            }
            if let Some(&dt) = target.tangents.get(i) {
                tangent += Vec3::from_array(dt) * weight;
            }
        }
        if node.skin.is_some() && !p.normals.is_empty() {
            let mut linear = Mat3::ZERO;
            for set in &p.influences {
                for (j, w) in set.joints[i].into_iter().zip(set.weights[i]) {
                    if w != 0. {
                        linear += palette[usize::from(j)] * w;
                    }
                }
            }
            let det = linear.determinant();
            ensure!(
                det.is_finite() && det != 0.,
                "E_SKIN: singular tangent frame"
            );
            normal = linear.inverse().transpose() * normal;
            tangent = linear * tangent;
            sign *= det.signum();
        }
        v.position = pos.to_array();
        v.normal = normal.to_array();
        v.tangent = tangent.extend(sign).to_array();
    }
    Ok(())
}

fn orthogonal(n: Vec3, t: Vec3) -> Vec3 {
    (t - n * n.dot(t))
        .try_normalize()
        .unwrap_or_else(|| n.any_orthonormal_vector())
}

fn complete_face(face: &mut [Vertex; 3], flat: bool) {
    let [a, b, c] = face.map(|v| Vec3::from_array(v.position));
    let [u, v, w] = face.map(|vertex| Vec2::from_array(vertex.uv));
    let (du, dv) = (v - u, w - u);
    let (e, f) = (b - a, c - a);
    let normal = e.cross(f).try_normalize().unwrap_or(Vec3::Y);
    let det = du.perp_dot(dv);
    let (t, b) = if det.abs() > 1e-12 {
        ((e * dv.y - f * du.y) / det, (f * du.x - e * dv.x) / det)
    } else {
        (Vec3::ZERO, Vec3::ZERO)
    };
    for corner in face {
        let n = if flat {
            normal
        } else {
            Vec3::from_array(corner.normal)
                .try_normalize()
                .unwrap_or(normal)
        };
        let t = orthogonal(n, t);
        let sign = if n.cross(t).dot(b) < 0. { -1. } else { 1. };
        corner.normal = n.to_array();
        corner.tangent = t.extend(sign).to_array();
    }
}

pub(super) fn bounds(geometry: &Geometry) -> Bounds {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for vertex in &geometry.vertices {
        let point = Vec3::from_array(vertex.position);
        min = min.min(point);
        max = max.max(point);
    }
    Bounds {
        min: min.to_array(),
        max: max.to_array(),
    }
}
