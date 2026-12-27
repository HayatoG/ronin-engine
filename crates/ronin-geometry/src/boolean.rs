//! Experimental, regularized solid operations for two axis-aligned boxes.
//! Every cutting plane is an original box plane. No voxel quantization.
use crate::{Face, Mesh, triangulate};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

const MIN_SPAN_M: f64 = 1e-5;
type Cell = [usize; 3];
type Grid = [Vec<f32>; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Union,
    Intersection,
    /// The portion of the first solid outside the second.
    Difference,
}

struct Solid<'a> {
    low: [f32; 3],
    high: [f32; 3],
    materials: [[&'a str; 2]; 3],
}

impl<'a> Solid<'a> {
    fn read(mesh: &'a Mesh) -> Result<Self> {
        ensure!(
            mesh.positions.len() == 8
                && (6..=12).contains(&mesh.faces.len())
                && mesh
                    .faces
                    .iter()
                    .all(|f| (3..=4).contains(&f.corners.len())),
            "E_BOOLEAN_PROFILE: expected eight box corners and six sides"
        );
        mesh.validate(true)?;
        let low = std::array::from_fn(|i| {
            mesh.positions
                .iter()
                .map(|p| p[i])
                .fold(f32::INFINITY, f32::min)
        });
        let high = std::array::from_fn(|i| {
            mesh.positions
                .iter()
                .map(|p| p[i])
                .fold(f32::NEG_INFINITY, f32::max)
        });
        let mut seen = BTreeSet::new();
        for p in &mesh.positions {
            ensure!(
                (0..3).all(|i| p[i] == low[i] || p[i] == high[i]),
                "E_BOOLEAN_PROFILE: box is not axis-aligned"
            );
            ensure!(
                seen.insert([p[0] == high[0], p[1] == high[1], p[2] == high[2]]),
                "E_BOOLEAN_PROFILE: repeated corner"
            );
        }
        let mut areas = [[0; 2]; 3];
        let mut materials = [[""; 2]; 3];
        for face in &mesh.faces {
            let p = mesh.positions[face.corners[0].vertex];
            let axis = (0..3)
                .find(|&i| {
                    face.corners
                        .iter()
                        .all(|c| mesh.positions[c.vertex][i] == p[i])
                })
                .context("E_BOOLEAN_PROFILE: diagonal surface")?;
            let side = usize::from(p[axis] == high[axis]);
            ensure!(
                areas[axis][side] == 0 || materials[axis][side] == face.material,
                "E_BOOLEAN_PROFILE: one material required per box side"
            );
            materials[axis][side] = &face.material;
            // A triangle with three distinct rectangle corners covers half that side.
            areas[axis][side] += face.corners.len() - 2;
        }
        ensure!(areas == [[2, 2]; 3], "E_BOOLEAN_PROFILE: incomplete box");
        Ok(Self {
            low,
            high,
            materials,
        })
    }

    fn contains(&self, grid: &Grid, c: Cell) -> bool {
        (0..3).all(|i| self.low[i] <= grid[i][c[i]] && grid[i][c[i] + 1] <= self.high[i])
    }
}

fn boundary(
    mesh: &mut Mesh,
    indices: &mut BTreeMap<Cell, usize>,
    grid: &Grid,
    cell: Cell,
    axis: usize,
    high: bool,
    material: &str,
) -> Result<()> {
    let mut keys = [cell; 4];
    for k in &mut keys {
        k[axis] += usize::from(high);
    }
    // e_(i+1) cross e_(i+2) = e_i, reversed on the low side.
    for j in [1, 2] {
        keys[j][(axis + 1) % 3] += 1;
    }
    for j in [2, 3] {
        keys[j][(axis + 2) % 3] += 1;
    }
    if !high {
        keys.reverse();
    }
    let ring = keys.map(|key| {
        *indices.entry(key).or_insert_with(|| {
            mesh.positions
                .push(std::array::from_fn(|i| grid[i][key[i]]));
            mesh.positions.len() - 1
        })
    });
    let face = mesh.face(&ring, material)?;
    for tri in triangulate(&face, mesh)? {
        mesh.faces.push(Face {
            corners: tri.map(|i| face.corners[i]).to_vec(),
            material: material.into(),
        });
    }
    Ok(())
}

/// Return None for the empty regularized solid. Non-manifold edges or points,
/// enclosed voids, and thin fragments are rejected without changing inputs.
pub fn apply(a: &Mesh, b: &Mesh, op: Operation) -> Result<Option<Mesh>> {
    let a = Solid::read(a)?;
    let b = Solid::read(b)?;
    if op == Operation::Difference {
        ensure!(
            !(0..3).all(|i| a.low[i] < b.low[i] && b.high[i] < a.high[i]),
            "E_BOOLEAN_CAVITY: nested closed shells are outside this profile"
        );
    }
    let grid: Grid = std::array::from_fn(|i| {
        let mut cuts = vec![a.low[i], a.high[i], b.low[i], b.high[i]];
        cuts.sort_by(f32::total_cmp);
        cuts.dedup();
        cuts
    });
    let mut cells = BTreeSet::new();
    for x in 0..grid[0].len() - 1 {
        for y in 0..grid[1].len() - 1 {
            for z in 0..grid[2].len() - 1 {
                let c = [x, y, z];
                let (left, right) = (a.contains(&grid, c), b.contains(&grid, c));
                let keep = match op {
                    Operation::Union => left || right,
                    Operation::Intersection => left && right,
                    Operation::Difference => left && !right,
                };
                if keep {
                    ensure!(
                        (0..3).all(|i| f64::from(grid[i][c[i] + 1]) - f64::from(grid[i][c[i]])
                            >= MIN_SPAN_M),
                        "E_BOOLEAN_FRAGMENT: cell thinner than {MIN_SPAN_M} m"
                    );
                    cells.insert(c);
                }
            }
        }
    }
    if cells.is_empty() {
        return Ok(None);
    }
    let mut mesh = Mesh::default();
    let mut indices = BTreeMap::new();
    for &c in &cells {
        for axis in 0..3 {
            for high in [false, true] {
                let mut adjacent = c;
                if let Some(i) = c[axis].checked_add_signed(if high { 1 } else { -1 }) {
                    adjacent[axis] = i;
                    if cells.contains(&adjacent) {
                        continue;
                    }
                }
                let side = usize::from(high);
                let plane = grid[axis][c[axis] + side];
                let a_plane = if high { a.high[axis] } else { a.low[axis] };
                let material = if a.contains(&grid, c) && plane == a_plane {
                    a.materials[axis][side]
                } else {
                    // A cut exposes the reverse side of the cutter.
                    b.materials[axis][if op == Operation::Difference {
                        1 - side
                    } else {
                        side
                    }]
                };
                boundary(&mut mesh, &mut indices, &grid, c, axis, high, material)?;
            }
        }
    }
    mesh.validate(true)
        .context("E_BOOLEAN_TOPOLOGY: result is not a closed oriented manifold")?;
    Ok(Some(mesh))
}

#[cfg(test)]
mod tests {
    use super::{Operation::*, *};
    use crate::primitive;
    use glam::{DVec3, Quat, Vec3};

    fn block(size: [f32; 3], center: [f32; 3], material: &str) -> Result<Mesh> {
        let mut mesh = primitive("box", size, 0, &[])?;
        for p in &mut mesh.positions {
            *p = (Vec3::from_array(*p) + Vec3::from_array(center)).to_array();
        }
        for face in &mut mesh.faces {
            face.material = material.into();
        }
        Ok(mesh)
    }

    fn check(mesh: &Mesh, volume: f64, inside: impl Fn(DVec3) -> bool) -> Result<()> {
        let report = mesh.diagnose();
        assert!(report.valid_for(true), "{report:?}");
        assert!(mesh.adjacency()?.edges.values().all(|uses| uses.len() == 2));
        let mut measured = 0.;
        for face in &mesh.faces {
            assert_eq!(face.corners.len(), 3);
            let [a, b, c] = [0, 1, 2].map(|i| mesh.point(face.corners[i].vertex).unwrap());
            let area = (b - a).cross(c - a);
            assert!(area.length() >= MIN_SPAN_M * MIN_SPAN_M);
            let n = area.normalize();
            let center = (a + b + c) / 3.;
            assert!(
                inside(center - n * 1e-6),
                "incorrect inner side at {center:?}"
            );
            assert!(!inside(center + n * 1e-6), "interior face at {center:?}");
            assert!(
                face.corners
                    .iter()
                    .all(|corner| Vec3::from_array(corner.normal).as_dvec3().dot(n) > 0.99999)
            );
            measured += a.dot(b.cross(c)) / 6.;
        }
        assert!(
            (measured - volume).abs() < 1e-9,
            "expected {volume} m³, measured {measured}"
        );
        Ok(())
    }

    #[test]
    fn analytic_volume_and_normals_include_coplanar_and_disconnected_cases() -> Result<()> {
        let a = block([2.; 3], [0.; 3], "oak")?;
        for (center, overlap) in [
            ([0., 0., 0.], 8.),
            ([0.5, 0., 0.], 6.),
            ([1., 1., 1.], 1.),
            ([2., 0., 0.], 0.),
            ([3., 0., 0.], 0.),
        ] {
            let b = block([2.; 3], center, "iron")?;
            let offset = Vec3::from_array(center).as_dvec3();
            for (op, expected) in [
                (Union, 16. - overlap),
                (Intersection, overlap),
                (Difference, 8. - overlap),
            ] {
                let result = apply(&a, &b, op)?;
                if expected == 0. {
                    assert!(result.is_none());
                    continue;
                }
                check(&result.unwrap(), expected, |p| {
                    let left = p.abs().max_element() <= 1.;
                    let right = (p - offset).abs().max_element() <= 1.;
                    match op {
                        Union => left || right,
                        Intersection => left && right,
                        Difference => left && !right,
                    }
                })?;
            }
        }
        Ok(())
    }

    #[test]
    fn through_cut_uses_cutter_material_and_leaves_a_manifold_tunnel() -> Result<()> {
        let a = block([2.; 3], [0.; 3], "oak")?;
        let tool = block([1., 4., 1.], [0.; 3], "iron")?;
        let result = apply(&a, &tool, Difference)?.unwrap();
        check(&result, 6., |p| {
            p.abs().max_element() <= 1. && p.x.abs().max(p.z.abs()) >= 0.5
        })?;
        assert_eq!(
            result.faces.iter().filter(|f| f.material == "iron").count(),
            8
        );
        let adj = result.adjacency()?;
        assert_eq!(adj.component(0)?.len(), result.faces.len());
        assert_eq!(result.positions.len() + result.faces.len(), adj.edges.len());
        Ok(())
    }

    #[test]
    fn invalid_or_unsupported_solids_do_not_mutate_the_input() -> Result<()> {
        let a = block([2.; 3], [0.; 3], "oak")?;
        let saved = a.clone();
        let mut open = a.clone();
        open.faces.pop();
        assert!(apply(&a, &open, Union).is_err());
        let mut tilted = a.clone();
        let rotation = Quat::from_rotation_y(0.5);
        for point in &mut tilted.positions {
            *point = (rotation * Vec3::from_array(*point)).to_array();
        }
        for corner in tilted.faces.iter_mut().flat_map(|f| &mut f.corners) {
            corner.normal = (rotation * Vec3::from_array(corner.normal)).to_array();
            let t = Vec3::from_slice(&corner.tangent[..3]);
            corner.tangent = (rotation * t).extend(corner.tangent[3]).to_array();
        }
        tilted.validate(true)?;
        assert!(
            apply(&a, &tilted, Union)
                .unwrap_err()
                .to_string()
                .starts_with("E_BOOLEAN_PROFILE")
        );
        for center in [[2., 2., 0.], [2., 2., 2.]] {
            let touching = block([2.; 3], center, "iron")?;
            assert!(
                apply(&a, &touching, Union)
                    .unwrap_err()
                    .to_string()
                    .starts_with("E_BOOLEAN_TOPOLOGY")
            );
        }
        let sliver = block([2.; 3], [1.9999995, 0., 0.], "iron")?;
        assert!(
            apply(&a, &sliver, Intersection)
                .unwrap_err()
                .to_string()
                .starts_with("E_BOOLEAN_FRAGMENT")
        );
        let inside = block([1.; 3], [0.; 3], "iron")?;
        assert!(
            apply(&a, &inside, Difference)
                .unwrap_err()
                .to_string()
                .starts_with("E_BOOLEAN_CAVITY")
        );
        assert_eq!(saved, a);
        Ok(())
    }
}
