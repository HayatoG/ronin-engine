//! Explicit projections only. Shared positions retain separate corner attributes.
use crate::{Face, Mesh, edge, triangulate};
use anyhow::{Context, Result, bail, ensure};
use glam::{Vec2, Vec3};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Diagnostics {
    pub islands: Vec<Vec<usize>>,
    pub degenerate_faces: Vec<usize>,
    pub overlapping_faces: Vec<[usize; 2]>,
    pub overlapping_islands: Vec<[usize; 2]>,
}

fn uv(f: &Face, i: usize) -> Vec2 {
    Vec2::from_array(f.corners[i].uv)
}
fn point(m: &Mesh, f: &Face, i: usize) -> Vec3 {
    Vec3::from_array(m.positions[f.corners[i].vertex])
}

pub fn project(mesh: &mut Mesh, mode: &str) -> Result<()> {
    mesh.validate(false)?;
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for &p in &mesh.positions {
        lo = lo.min(p.into());
        hi = hi.max(p.into());
    }
    let size = (hi - lo).max(Vec3::splat(1e-10));
    let cols = (mesh.faces.len() as f32).sqrt().ceil();
    let mut candidate = mesh.clone();
    for (i, f) in candidate.faces.iter_mut().enumerate() {
        let n = Vec3::from_array(f.corners[0].normal).abs();
        let mut values: Vec<Vec2> = Vec::new();
        for c in &f.corners {
            let p = (Vec3::from_array(mesh.positions[c.vertex]) - lo) / size;
            values.push(match mode {
                "planar" => Vec2::new(p.x, p.z),
                "box" => {
                    if n.y >= n.x.max(n.z) {
                        Vec2::new(p.x, p.z)
                    } else if n.x >= n.z {
                        Vec2::new(p.z, p.y)
                    } else {
                        Vec2::new(p.x, p.y)
                    }
                }
                "cylindrical" if n.y > 0.999 => Vec2::new(p.x, p.z),
                "cylindrical" => Vec2::new(
                    0.5 + (p.z - 0.5).atan2(p.x - 0.5) / std::f32::consts::TAU,
                    1. - p.y,
                ),
                _ => bail!("E_CONTRACT: unknown projection"),
            });
        }
        let min = values
            .iter()
            .copied()
            .reduce(Vec2::min)
            .context("E_UV: no corners")?;
        let max = values.iter().copied().reduce(Vec2::max).unwrap();
        for (c, mut v) in f.corners.iter_mut().zip(values) {
            if mode == "box" {
                let origin = Vec2::new(i as f32 % cols, (i as f32 / cols).floor());
                v = (origin
                    + Vec2::splat(0.025)
                    + (v - min) / (max - min).max(Vec2::splat(1e-10)) * 0.95)
                    / cols;
            }
            if mode == "cylindrical" && n.y <= 0.999 && max.x - min.x > 0.5 && v.x < 0.5 {
                v.x += 1.;
            }
            c.uv = v.into();
        }
    }
    tangents(&mut candidate)?;
    *mesh = candidate;
    Ok(())
}

pub fn tangents(mesh: &mut Mesh) -> Result<usize> {
    mesh.validate(false)?;
    let mut updates = vec![];
    for f in &mesh.faces {
        let mut s = vec![(Vec3::ZERO, Vec3::ZERO); f.corners.len()];
        for tri in triangulate(f, mesh)? {
            let [a, b, c] = tri.map(|i| point(mesh, f, i));
            let [u, v, w] = tri.map(|i| uv(f, i));
            let (v, w) = (v - u, w - u);
            let area = v.perp_dot(w);
            ensure!(area.abs() > 1e-12, "E_UV: degenerate triangle");
            let tangent = ((b - a) * w.y - (c - a) * v.y) / area;
            let bitangent = ((c - a) * v.x - (b - a) * w.x) / area;
            for i in tri {
                s[i].0 += tangent;
                s[i].1 += bitangent;
            }
        }
        for (corner, (s, b)) in f.corners.iter().zip(s) {
            let n = Vec3::from_array(corner.normal);
            let t = (s - n * n.dot(s))
                .try_normalize()
                .context("E_UV: invalid tangent")?;
            updates.push(
                t.extend(if n.cross(t).dot(b) < 0. { -1. } else { 1. })
                    .to_array(),
            );
        }
    }
    let count = updates.len();
    for (corner, value) in mesh
        .faces
        .iter_mut()
        .flat_map(|f| &mut f.corners)
        .zip(updates)
    {
        corner.tangent = value;
    }
    Ok(count)
}

fn overlap(a: [Vec2; 3], b: [Vec2; 3]) -> bool {
    for tri in [a, b] {
        for i in 0..3 {
            let axis = (tri[(i + 1) % 3] - tri[i]).perp().normalize_or_zero();
            let span = |v: [Vec2; 3]| {
                v.into_iter()
                    .map(|p| p.dot(axis))
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), x| {
                        (l.min(x), h.max(x))
                    })
            };
            let (l, h) = span(a);
            let (l2, h2) = span(b);
            if h.min(h2) - l.max(l2) <= 1e-7 {
                return false;
            }
        }
    }
    true
}

pub fn diagnose(mesh: &Mesh) -> Result<Diagnostics> {
    mesh.validate(false)?;
    let adj = mesh.adjacency()?;
    let mut neighbors = vec![vec![]; mesh.faces.len()];
    for (&[a, b], uses) in &adj.edges {
        let [i, j] = uses.as_slice() else { continue };
        let attr = |f: usize, k| {
            mesh.faces[f]
                .corners
                .iter()
                .find(|c| c.vertex == k)
                .map(|c| c.uv)
        };
        if attr(*i, a) == attr(*j, a) && attr(*i, b) == attr(*j, b) {
            neighbors[*i].push(*j);
            neighbors[*j].push(*i);
        }
    }
    let mut island = vec![usize::MAX; mesh.faces.len()];
    let mut islands = vec![];
    let mut tris = vec![];
    let mut bad = std::collections::BTreeSet::new();
    for (i, f) in mesh.faces.iter().enumerate() {
        if island[i] == usize::MAX {
            let mut stack = vec![i];
            let mut members = vec![];
            while let Some(k) = stack.pop() {
                if island[k] != usize::MAX {
                    continue;
                }
                island[k] = islands.len();
                members.push(k);
                stack.extend(&neighbors[k]);
            }
            islands.push(members);
        }
        for tri in triangulate(f, mesh)? {
            let t = tri.map(|k| uv(f, k));
            if (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() <= 1e-12 {
                bad.insert(i);
                continue;
            }
            tris.push((
                t.into_iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
                t.into_iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max),
                t,
                i,
            ));
        }
    }
    tris.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut faces = std::collections::BTreeSet::new();
    let mut groups = std::collections::BTreeSet::new();
    let mut comparisons = 0;
    for (k, &(_, hi, a, i)) in tris.iter().enumerate() {
        for &(lo, _, b, j) in &tris[k + 1..] {
            if lo >= hi {
                break;
            }
            comparisons += 1;
            ensure!(
                comparisons <= 20_000_000 && faces.len() < 100000,
                "E_LIMIT: UV overlap analysis"
            );
            if overlap(a, b) {
                faces.insert(edge(i, j));
                if island[i] != island[j] {
                    groups.insert(edge(island[i], island[j]));
                }
            }
        }
    }
    Ok(Diagnostics {
        islands,
        degenerate_faces: bad.into_iter().collect(),
        overlapping_faces: faces.into_iter().collect(),
        overlapping_islands: groups.into_iter().collect(),
    })
}

#[test]
fn seams_and_degenerate_projection() -> Result<()> {
    let mut m = crate::primitive("box", [1.; 3], 16, &[])?;
    assert!(!diagnose(&m)?.overlapping_faces.is_empty());
    project(&mut m, "box")?;
    let d = diagnose(&m)?;
    assert!(d.overlapping_islands.is_empty() && d.overlapping_faces.is_empty());
    assert_eq!(d.islands.len(), 6);
    let saved = m.clone();
    assert!(project(&mut m, "planar").is_err());
    assert_eq!(m, saved);
    let mut plane = crate::primitive("plane", [1.; 3], 16, &[])?;
    project(&mut plane, "planar")?;
    let sign = plane.faces[0].corners[0].tangent[3];
    for c in &mut plane.faces[0].corners {
        c.uv[0] *= -1.;
    }
    tangents(&mut plane)?;
    assert_eq!(-sign, plane.faces[0].corners[0].tangent[3]);
    let mut cylinder = crate::primitive("cylinder", [1.; 3], 16, &[])?;
    project(&mut cylinder, "cylindrical")?;
    assert!(diagnose(&cylinder)?.degenerate_faces.is_empty());
    Ok(())
}
