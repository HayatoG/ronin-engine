//! Positive offsets of one planar, convex disk in a closed, oriented mesh.
//! The disk must be on a supporting plane. This excludes outward collisions
//! with geometry above the plane. Refuse holes, ambiguous boundaries, folds
//! and offsets that would require a change of the disk's triangulation.
//! The source is immutable. A face map lists the original cap at its existing
//! index followed by any generated rim faces along that face's boundary.
use crate::{Mesh, edge, polygon, triangulate};
use anyhow::{Context, Result, ensure};
use glam::{DVec2, DVec3, Vec3};
use std::collections::{BTreeMap, BTreeSet};

struct Rim {
    vertex: usize,
    owner: usize,
    point: DVec3,
    inward: DVec3,
}

struct Region {
    selected: BTreeSet<usize>,
    interior: Vec<usize>,
    rim: Vec<Rim>,
    normal: DVec3,
    tolerance: f64,
}

fn collect(mesh: &Mesh, faces: &[usize]) -> Result<Region> {
    ensure!(!faces.is_empty(), "E_SELECTION: empty region");
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    ensure!(
        selected.len() == faces.len() && selected.last().is_some_and(|&i| i < mesh.faces.len()),
        "E_SELECTION: duplicate or missing face"
    );
    mesh.validate(true)?;
    let adjacency = mesh.adjacency()?;
    let mut next = BTreeMap::new();
    let mut vertices = BTreeSet::new();
    let mut axis = None::<DVec3>;
    for &i in &selected {
        let corners = &mesh.faces[i].corners;
        let points = polygon::points(mesh, corners.iter().map(|c| c.vertex))?;
        let n = polygon::normal(&points)?;
        ensure!(
            axis.get_or_insert(n).dot(n) > 1. - 1e-6,
            "E_REGION: incompatible face normals"
        );
        for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            let (a, b) = (a.vertex, b.vertex);
            vertices.insert(a);
            let incident = &adjacency.edges[&edge(a, b)];
            // Shared internal edges stay on the cap and never make a wall.
            if incident.iter().any(|other| !selected.contains(other)) {
                ensure!(
                    next.insert(a, (b, i)).is_none(),
                    "E_REGION: branching boundary"
                );
            }
        }
    }
    let normal = axis.context("E_REGION: no oriented faces")?;
    ensure!(
        (3..=polygon::MAX_CORNERS).contains(&next.len()),
        "E_REGION: invalid rim size"
    );
    let start = *next.keys().next().context("E_REGION: no boundary")?;
    let mut vertex = start;
    let mut rim = Vec::with_capacity(next.len());
    loop {
        let (end, owner) = next.remove(&vertex).context("E_REGION: broken boundary")?;
        let point = mesh.point(vertex)?;
        let inward = normal
            .cross(mesh.point(end)? - point)
            .try_normalize()
            .context("E_REGION: invalid edge")?;
        rim.push(Rim {
            vertex,
            owner,
            point,
            inward,
        });
        vertex = end;
        if vertex == start {
            break;
        }
    }
    ensure!(
        next.is_empty(),
        "E_REGION: holes or disconnected components"
    );
    let origin = rim[0].point;
    let tolerance = rim
        .iter()
        .map(|r| r.point.distance(origin))
        .fold(0., f64::max)
        * 1e-6;
    ensure!(
        rim.len().saturating_mul(vertices.len()) <= 16_777_216,
        "E_LIMIT: region too complex"
    );
    for i in 0..mesh.positions.len() {
        let point = mesh.point(i)?;
        let height = (point - origin).dot(normal);
        ensure!(
            height <= tolerance,
            "E_INTERSECTION: selection must lie on a supporting plane"
        );
        if vertices.contains(&i) {
            ensure!(height.abs() <= tolerance, "E_REGION: nonplanar selection");
            ensure!(
                rim.iter()
                    .all(|r| (point - r.point).dot(r.inward) >= -tolerance),
                "E_REGION: nonconvex or crossing contour"
            );
        }
    }
    for r in &rim {
        vertices.remove(&r.vertex);
    }
    ensure!(
        vertices.iter().all(|&v| adjacency.vertex_faces[v]
            .iter()
            .all(|f| selected.contains(f))),
        "E_REGION: interior vertex shared outside selection"
    );
    let triangles = mesh.faces.iter().try_fold(2 * rim.len(), |count, face| {
        count.checked_add(face.corners.len() - 2)
    });
    ensure!(
        triangles.is_some_and(|n| n <= 5_000_000),
        "E_LIMIT: triangle budget"
    );
    Ok(Region {
        selected,
        interior: vertices.into_iter().collect(),
        rim,
        normal,
        tolerance,
    })
}

#[derive(Clone, Copy)]
enum Mode {
    Extrude,
    Inset,
}

impl Region {
    fn shifted(&self, i: usize, d: f64, mode: Mode) -> Result<[f32; 3]> {
        let corner = &self.rim[i];
        let shift = match mode {
            Mode::Extrude => self.normal * d,
            Mode::Inset => {
                // Intersection of the two inward-offset edge lines. This
                // also handles a subdivision vertex on a straight edge.
                let previous = &self.rim[(i + self.rim.len() - 1) % self.rim.len()];
                let denominator = 1. + previous.inward.dot(corner.inward);
                ensure!(denominator > 1e-12, "E_REGION: unstable miter");
                (previous.inward + corner.inward) * (d / denominator)
            }
        };
        let new = (corner.point + shift).as_vec3();
        ensure!(
            new.is_finite() && new.as_dvec3() != corner.point,
            "E_REGION: offset unrepresentable"
        );
        Ok(new.to_array())
    }

    fn check_inset(&self, mesh: &Mesh, new: &BTreeMap<usize, usize>, distance: f64) -> Result<()> {
        for (a, b) in self.rim.iter().zip(self.rim.iter().cycle().skip(1)) {
            let pa = mesh.point(new[&a.vertex])?;
            let pb = mesh.point(new[&b.vertex])?;
            ensure!(
                (pb - pa).dot(b.point - a.point) > 0.,
                "E_THICKNESS: offset collapses or reverses an edge"
            );
            ensure!(
                self.rim
                    .iter()
                    .all(|r| (pa - r.point).dot(r.inward) >= distance - self.tolerance),
                "E_THICKNESS: offset crosses the contour"
            );
        }
        // Interior positions remain fixed for an inset. Reject before the
        // shrinking ring can overtake one of them.
        for &i in &self.interior {
            let p = mesh.point(i)?;
            ensure!(
                self.rim
                    .iter()
                    .all(|r| (p - r.point).dot(r.inward) > distance + self.tolerance),
                "E_THICKNESS: interior vertex would cross the contour"
            );
        }
        Ok(())
    }
}

// Insetting can change texture derivatives. Keep each cap's UVs and normals,
// and recalculate only the affected tangents from the selected face's UVs.
fn cap_tangents(mesh: &mut Mesh, idx: usize) -> Result<()> {
    let face = &mesh.faces[idx];
    let mut sums = vec![(DVec3::ZERO, DVec3::ZERO); face.corners.len()];
    for tri in triangulate(face, mesh)? {
        let [a, b, c] = tri.map(|i| face.corners[i]);
        let p = mesh.point(a.vertex)?;
        let (e, f) = (mesh.point(b.vertex)? - p, mesh.point(c.vertex)? - p);
        let uv = |p: [f32; 2]| DVec2::from_array(p.map(f64::from));
        let (u, v) = (uv(b.uv) - uv(a.uv), uv(c.uv) - uv(a.uv));
        let det = u.perp_dot(v);
        ensure!(det.abs() > 1e-14, "E_UV_DEGENERATE: selected face {idx}");
        for i in tri {
            sums[i].0 += (e * v.y - f * u.y) / det;
            sums[i].1 += (f * u.x - e * v.x) / det;
        }
    }
    for (corner, (t, b)) in mesh.faces[idx].corners.iter_mut().zip(sums) {
        let n = Vec3::from_array(corner.normal).as_dvec3().normalize();
        let tangent = (t - n * t.dot(n))
            .try_normalize()
            .context("E_UV_DEGENERATE: tangent")?;
        let sign = n.cross(tangent).dot(b);
        ensure!(
            sign.is_finite() && sign != 0.,
            "E_UV_DEGENERATE: handedness"
        );
        corner.tangent = tangent.as_vec3().extend(sign.signum() as f32).to_array();
    }
    Ok(())
}

fn apply(
    mesh: &Mesh,
    faces: &[usize],
    distance: f32,
    mode: Mode,
) -> Result<(Mesh, Vec<Vec<usize>>)> {
    ensure!(
        distance.is_finite() && distance > 0.,
        "E_DISTANCE: expected a positive finite distance"
    );
    let distance = f64::from(distance);
    let region = collect(mesh, faces)?;
    let mut out = mesh.clone();
    let mut map: Vec<_> = (0..mesh.faces.len()).map(|i| vec![i]).collect();
    let mut new = BTreeMap::new();
    for (i, r) in region.rim.iter().enumerate() {
        new.insert(r.vertex, out.positions.len());
        out.positions.push(region.shifted(i, distance, mode)?);
    }
    match mode {
        Mode::Inset => region.check_inset(&out, &new, distance)?,
        Mode::Extrude => {
            for &i in &region.interior {
                out.positions[i] = (mesh.point(i)? + region.normal * distance)
                    .as_vec3()
                    .to_array();
            }
        }
    }
    for &idx in &region.selected {
        for c in &mut out.faces[idx].corners {
            if let Some(&v) = new.get(&c.vertex) {
                c.vertex = v;
            }
        }
        if matches!(mode, Mode::Inset) {
            cap_tangents(&mut out, idx)?;
        }
    }
    for (a, b) in region.rim.iter().zip(region.rim.iter().cycle().skip(1)) {
        let ring = [a.vertex, b.vertex, new[&b.vertex], new[&a.vertex]];
        let wall = out.face(&ring, &mesh.faces[a.owner].material)?;
        map[a.owner].push(out.faces.len());
        out.faces.push(wall);
    }
    out.validate(true)?;
    Ok((out, map))
}

/// Translate a supporting patch outward by `distance` metres, extending
/// only boundary edges. Per-corner seams on the translated cap survive.
pub fn extrude_faces(
    mesh: &Mesh,
    faces: &[usize],
    distance: f32,
) -> Result<(Mesh, Vec<Vec<usize>>)> {
    apply(mesh, faces, distance, Mode::Extrude)
}

/// Create a coplanar rim of constant perpendicular width in metres.
/// Reject miter collapse, disjoint patches and topology-changing insets.
pub fn inset(mesh: &Mesh, faces: &[usize], distance: f32) -> Result<(Mesh, Vec<Vec<usize>>)> {
    apply(mesh, faces, distance, Mode::Inset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Face, primitive};

    fn cube() -> Mesh {
        primitive("box", [2.; 3], 0, &[]).unwrap()
    }

    fn split_cap() -> Mesh {
        let mut mesh = cube();
        let old = mesh.faces[1].clone();
        let tri = |indices: [usize; 3], name: &str| Face {
            corners: indices.map(|i| old.corners[i]).to_vec(),
            material: name.into(),
        };
        mesh.faces[1] = tri([0, 1, 2], "oak");
        mesh.faces.push(tri([0, 2, 3], "brass"));
        // Deliberately introduce a seam on the neighboring face.
        mesh.faces[2].corners[1].uv = [0.37, 0.62];
        mesh
    }

    #[test]
    fn t08_extrude_keeps_uv_seam_and_creates_no_internal_wall() -> Result<()> {
        let mesh = split_cap();
        let (out, map) = extrude_faces(&mesh, &[1, 6], 0.5)?;
        out.validate(true)?;
        assert_eq!(out.positions.len(), 12);
        assert_eq!(out.faces.len(), 11);
        assert_eq!(map.len(), 7);
        for i in [0, 2, 3, 4, 5] {
            assert_eq!(map[i], [i]);
            assert_eq!(out.faces[i], mesh.faces[i]);
        }
        for i in [1, 6] {
            assert_eq!(map[i].len(), 3);
            assert_eq!(map[i][0], i);
            assert!(
                map[i]
                    .iter()
                    .all(|&f| out.faces[f].material == mesh.faces[i].material)
            );
            for (prior, cap) in mesh.faces[i].corners.iter().zip(&out.faces[i].corners) {
                assert_eq!(prior.uv, cap.uv);
                assert_eq!(prior.normal, cap.normal);
                assert_eq!(prior.tangent, cap.tangent);
                assert_eq!(out.positions[cap.vertex][1], 1.5);
            }
        }
        let diagonal = edge(
            out.faces[1].corners[0].vertex,
            out.faces[1].corners[2].vertex,
        );
        assert_eq!(out.adjacency()?.edges[&diagonal], vec![1, 6]);
        assert_eq!((out, map), extrude_faces(&mesh, &[6, 1], 0.5)?);
        Ok(())
    }

    #[test]
    fn inset_has_metric_width_and_is_chainable() -> Result<()> {
        let mesh = split_cap();
        let (out, map) = inset(&mesh, &[1, 6], 0.25)?;
        assert_eq!(out.faces[2], mesh.faces[2]);
        for i in [1, 6] {
            for (prior, cap) in mesh.faces[i].corners.iter().zip(&out.faces[i].corners) {
                assert_eq!(prior.uv, cap.uv);
                let [x, y, z] = out.positions[cap.vertex];
                assert_eq!([x.abs(), y, z.abs()], [0.75, 1., 0.75]);
            }
            for &border in &map[i][1..] {
                assert!(out.faces[border].corners.iter().all(|c| c.normal[1] > 0.99));
            }
        }
        let (raised, _) = extrude_faces(&out, &[1, 6], 0.1)?;
        raised.validate(true)?;
        Ok(())
    }

    #[test]
    fn interior_vertex_reused_and_kept_inside_offset() -> Result<()> {
        let mut mesh = cube();
        mesh.positions.push([0., 1., 0.]);
        let rim = [7, 6, 5, 4];
        for i in 0..4 {
            let triangle = mesh.face(&[rim[i], rim[(i + 1) % 4], 8], "lid")?;
            if i == 0 {
                mesh.faces[1] = triangle
            } else {
                mesh.faces.push(triangle);
            }
        }
        let selection = [1, 6, 7, 8];
        let (out, _) = extrude_faces(&mesh, &selection, 0.25)?;
        assert_eq!(out.positions[8], [0., 1.25, 0.]);
        assert_eq!(out.positions.len(), 13);
        let (out, _) = inset(&mesh, &selection, 0.5)?;
        assert_eq!(out.positions[8], [0., 1., 0.]);
        Ok(())
    }

    #[test]
    fn t08_reject_open_or_inverted_without_mutation() -> Result<()> {
        let open = primitive("plane", [1., 0., 1.], 0, &[])?;
        let mut inverted = cube();
        inverted.faces[3].corners[0].normal = inverted.faces[3].corners[0].normal.map(|n| -n);
        for bad in [open, inverted] {
            let original = bad.clone();
            assert!(extrude_faces(&bad, &[0], 0.2).is_err());
            assert!(inset(&bad, &[0], 0.2).is_err());
            assert_eq!(bad, original);
        }
        Ok(())
    }

    #[test]
    fn declines_collapse_holes_concavity_and_ambiguous_selection() -> Result<()> {
        let mesh = cube();
        let prior = mesh.clone();
        for selection in [vec![1, 1], vec![1, 2], vec![1, 0], vec![], vec![999]] {
            assert!(extrude_faces(&mesh, &selection, 0.4).is_err());
        }
        for distance in [0., -0.1, 1., 1.01, f32::NAN, f32::INFINITY] {
            assert!(inset(&mesh, &[1], distance).is_err());
        }
        assert_eq!(mesh, prior);
        let (inset_mesh, map) = inset(&mesh, &[1], 0.2)?;
        assert!(inset(&inset_mesh, &map[1][1..], 0.05).is_err());
        let l = primitive(
            "profile.extrude",
            [2.; 3],
            0,
            &[[0., 0.], [2., 0.], [2., 1.], [1., 1.], [1., 2.], [0., 2.]],
        )?;
        assert!(extrude_faces(&l, &[1], 1.).is_err());
        Ok(())
    }

    #[test]
    fn reject_sweep_into_another_component() -> Result<()> {
        let mut mesh = cube();
        let upper = cube();
        mesh.positions
            .extend(upper.positions.into_iter().map(|[x, y, z]| [x, y + 3., z]));
        for mut face in upper.faces {
            for c in &mut face.corners {
                c.vertex += 8;
            }
            mesh.faces.push(face);
        }
        mesh.validate(true)?;
        assert!(
            extrude_faces(&mesh, &[1], 1.5)
                .unwrap_err()
                .to_string()
                .starts_with("E_INTERSECTION")
        );
        Ok(())
    }
}
