use crate::{Mesh, polygon::MAX_CORNERS};
use anyhow::{Result, bail, ensure};
use glam::{DVec2, Vec3};
use std::f64::consts::{PI, TAU};

const MAX_TRIANGLES: usize = 5_000_000;

fn append(mesh: &mut Mesh, vertices: &[usize]) -> Result<()> {
    mesh.faces.push(mesh.face(vertices, "default")?);
    Ok(())
}

/// Fit an XZ outline to the requested full dimensions. Opposite caps use
/// opposite rings, and all side faces share the same geometric vertices.
fn extrude(profile: &[[f32; 2]], size: [f32; 3]) -> Result<Mesh> {
    let profile = if profile.len() > 1 && profile.first() == profile.last() {
        &profile[..profile.len() - 1]
    } else {
        profile
    };
    let count = profile.len();
    ensure!(
        count >= 3,
        "E_PROFILE: expected one ring of at least three points"
    );
    ensure!(
        count <= MAX_CORNERS,
        "E_LIMIT: profile exceeds {MAX_CORNERS} corners"
    );
    let mut ring = Vec::with_capacity(count);
    let mut min = DVec2::splat(f64::INFINITY);
    let mut max = -min;
    for &[x, z] in profile {
        let point = DVec2::new(x as f64, z as f64);
        ensure!(point.is_finite(), "E_PROFILE: invalid point");
        min = min.min(point);
        max = max.max(point);
        ring.push(point);
    }
    ensure!(max.cmpgt(min).all(), "E_PROFILE: zero outline dimension");
    let area: f64 = ring
        .windows(2)
        .map(|ab| (ab[0] - ring[0]).perp_dot(ab[1] - ring[0]))
        .sum();
    if area < 0. {
        ring.reverse()
    }
    let extent = DVec2::new(size[0] as f64, size[2] as f64);
    let mut mesh = Mesh::default();
    for y in [-0.5 * size[1], 0.5 * size[1]] {
        for p in &ring {
            let v = ((*p - min) / (max - min) - DVec2::splat(0.5)) * extent;
            mesh.positions.push([v.x as f32, y, v.y as f32]);
        }
    }
    append(&mut mesh, &(0..count).collect::<Vec<_>>())?;
    append(&mut mesh, &(count..count * 2).rev().collect::<Vec<_>>())?;
    for i in 0..count {
        let j = (i + 1) % count;
        append(&mut mesh, &[i, i + count, j + count, j])?;
    }
    Ok(mesh)
}

fn circle(segments: usize) -> Result<Vec<[f32; 2]>> {
    ensure!(
        (3..=MAX_CORNERS).contains(&segments),
        "E_LIMIT: expected 3..={MAX_CORNERS} segments"
    );
    Ok((0..segments)
        .map(|i| {
            let (sin, cos) = (TAU * i as f64 / segments as f64).sin_cos();
            [cos as f32, sin as f32]
        })
        .collect())
}

fn sphere(size: [f32; 3], segments: usize) -> Result<Mesh> {
    let ring = circle(segments)?;
    let stacks = segments.div_ceil(4) * 2;
    let triangles = 2 * segments * (stacks - 1);
    ensure!(triangles <= MAX_TRIANGLES, "E_LIMIT: too many triangles");
    let mut mesh = Mesh {
        positions: Vec::with_capacity((stacks - 1) * segments + 2),
        faces: Vec::with_capacity(triangles),
    };
    mesh.positions.push([0., -1., 0.]);
    for layer in 1..stacks {
        let (y, radius) = (PI * (layer as f64 / stacks as f64 - 0.5)).sin_cos();
        for &[x, z] in &ring {
            mesh.positions
                .push([x * radius as f32, y as f32, z * radius as f32]);
        }
    }
    let north = mesh.positions.len();
    mesh.positions.push([0., 1., 0.]);
    // Fit sampled bounds exactly even if there is no vertex at every cardinal.
    let mut lo = Vec3::ZERO;
    let mut hi = Vec3::ZERO;
    for &p in &mesh.positions {
        lo = lo.min(Vec3::from_array(p));
        hi = hi.max(Vec3::from_array(p));
    }
    let size = Vec3::from_array(size);
    for p in &mut mesh.positions {
        *p = (((Vec3::from_array(*p) - lo) / (hi - lo) - Vec3::splat(0.5)) * size).to_array();
    }
    for i in 0..segments {
        let j = (i + 1) % segments;
        append(&mut mesh, &[0, 1 + i, 1 + j])?;
        for layer in 0..stacks - 2 {
            let a = 1 + i + segments * layer;
            let b = 1 + j + segments * layer;
            append(&mut mesh, &[a, a + segments, b + segments])?;
            append(&mut mesh, &[a, b + segments, b])?;
        }
        append(
            &mut mesh,
            &[north - segments + i, north, north - segments + j],
        )?;
    }
    Ok(mesh)
}

/// Dimensions are full extents in metres. The plane lies in XZ, facing +Y.
/// A profile is a single, optionally closed, XZ ring extruded along Y.
pub fn primitive(
    kind: &str,
    size: [f32; 3],
    segments: usize,
    profile: &[[f32; 2]],
) -> Result<Mesh> {
    ensure!(
        size.iter().all(|x| x.is_finite())
            && size[0] > 0.
            && size[2] > 0.
            && (size[1] > 0. || (kind == "plane" && size[1] == 0.)),
        "E_DIMENSION: expected positive finite extents"
    );
    match kind {
        "box" => extrude(&[[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]], size),
        "plane" => {
            let (x, z) = (0.5 * size[0], 0.5 * size[2]);
            let mut mesh = Mesh {
                positions: vec![[-x, 0., -z], [-x, 0., z], [x, 0., z], [x, 0., -z]],
                faces: vec![],
            };
            append(&mut mesh, &[0, 1, 2, 3])?;
            Ok(mesh)
        }
        "cylinder" => extrude(&circle(segments)?, size),
        "sphere" => sphere(size, segments),
        "profile.extrude" => extrude(profile, size),
        _ => bail!("E_PRIMITIVE: unsupported kind {kind}"),
    }
}
