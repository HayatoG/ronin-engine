//! Convex clipping. All cutting planes refer to the original geometry. Only
//! positions are shared across sides of a seam, never corner attributes.
use crate::{Corner, Edge, Face, Mesh, edge, polygon};
use anyhow::{Context, Result, ensure};
use glam::{DVec2, DVec3, Vec3};
use std::collections::{BTreeMap, BTreeSet};

type Edited = (Mesh, Vec<Vec<usize>>);

struct Plane {
    normal: DVec3,
    offset: f64,
    // Original faces spanning the bevel. A plain cut infers sources from
    // the faces that actually border its newly exposed section.
    bevel: Option<[usize; 2]>,
}

fn convex_normals(mesh: &Mesh) -> Result<Vec<DVec3>> {
    mesh.validate(true)?;
    ensure!(
        mesh.faces.len().saturating_mul(mesh.positions.len()) <= 32_000_000,
        "E_LIMIT: convexity checks"
    );
    let adj = mesh.adjacency()?;
    ensure!(
        adj.component(0)?.len() == mesh.faces.len(),
        "E_CONVEX: expected a single closed component"
    );
    let mut normals = Vec::new();
    for face in &mesh.faces {
        let points = polygon::points(mesh, face.corners.iter().map(|c| c.vertex))?;
        let normal = polygon::normal(&points)?;
        let span = points
            .iter()
            .map(|v| v.distance(points[0]))
            .fold(0., f64::max);
        for i in 0..mesh.positions.len() {
            ensure!(
                (mesh.point(i)? - points[0]).dot(normal) <= span * 1e-6,
                "E_CONVEX: vertex outside supporting plane"
            );
        }
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            let c = points[(i + 2) % points.len()];
            ensure!(
                (b - a).cross(c - b).dot(normal) >= -span * span * 1e-10,
                "E_CONVEX: concave face"
            );
        }
        normals.push(normal);
    }
    Ok(normals)
}

fn interpolate(a: Corner, b: Corner, t: f64, vertex: usize) -> Result<Corner> {
    ensure!(
        a.tangent[3] == b.tangent[3],
        "E_SEAM: handedness changes along edge"
    );
    let uv = |c: Corner| DVec2::from_array(c.uv.map(f64::from));
    let normal = |c: Corner| DVec3::from_array(c.normal.map(f64::from));
    let tangent = |c: Corner| {
        DVec3::new(
            c.tangent[0].into(),
            c.tangent[1].into(),
            c.tangent[2].into(),
        )
    };
    let n = normal(a)
        .lerp(normal(b), t)
        .try_normalize()
        .context("E_SEAM: opposing normals")?;
    let tangent = tangent(a).lerp(tangent(b), t);
    let tangent = (tangent - n * n.dot(tangent))
        .try_normalize()
        .context("E_SEAM: singular tangent")?;
    Ok(Corner {
        vertex,
        uv: uv(a).lerp(uv(b), t).as_vec2().to_array(),
        normal: n.as_vec3().to_array(),
        tangent: tangent.as_vec3().extend(a.tangent[3]).to_array(),
    })
}

// The only boundary of a split convex solid is its intersection with the
// cutting plane. Walk in reverse winding relative to each retained face.
fn boundary(mesh: &Mesh) -> Result<(Vec<usize>, BTreeSet<usize>)> {
    let adj = mesh.adjacency()?;
    let mut next = BTreeMap::new();
    let mut faces = BTreeSet::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        let corners = face.corners.iter().map(|c| c.vertex);
        for (a, b) in corners.clone().zip(corners.cycle().skip(1)) {
            if adj.edges[&edge(a, b)].len() == 1 {
                ensure!(next.insert(b, a).is_none(), "E_CUT: branching boundary");
                faces.insert(i);
            }
        }
    }
    let first = *next.keys().next().context("E_CUT: missing boundary")?;
    let mut ring = vec![first];
    let mut v = first;
    loop {
        v = next.remove(&v).context("E_CUT: open boundary")?;
        if v == first {
            break;
        }
        ring.push(v);
    }
    ensure!(
        next.is_empty() && ring.len() >= 3,
        "E_CUT: expected one planar ring"
    );
    Ok((ring, faces))
}

fn clip(mesh: &Mesh, owners: &[Vec<usize>], plane: Plane) -> Result<(Mesh, Vec<Vec<usize>>)> {
    let distances = mesh
        .positions
        .iter()
        .map(|&p| {
            let p = Vec3::from_array(p).as_dvec3();
            let d = plane.normal.dot(p) - plane.offset;
            let roundoff =
                f64::from(f32::EPSILON) * (p.abs().dot(plane.normal.abs()) + plane.offset.abs());
            if d.abs() <= roundoff { 0. } else { d }
        })
        .collect::<Vec<_>>();
    ensure!(
        distances.iter().any(|&d| d < 0.) && distances.iter().any(|&d| d > 0.),
        "E_CUT: plane must cross the interior"
    );
    let mut out = Mesh::default();
    let mut sources = vec![];
    let mut remap = vec![0; mesh.positions.len()];
    for (i, &p) in mesh.positions.iter().enumerate() {
        if distances[i] <= 0. {
            remap[i] = out.positions.len();
            out.positions.push(p);
        }
    }

    let mut crossings = BTreeMap::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        let mut corners = Vec::new();
        for (&a, &b) in face.corners.iter().zip(face.corners.iter().cycle().skip(1)) {
            let da = distances[a.vertex];
            let db = distances[b.vertex];
            if da <= 0. {
                corners.push(Corner {
                    vertex: remap[a.vertex],
                    ..a
                });
            }
            if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                let t = da / (da - db);
                let vertex = *crossings
                    .entry(edge(a.vertex, b.vertex))
                    .or_insert_with(|| {
                        let p = Vec3::from_array(mesh.positions[a.vertex]).as_dvec3();
                        let q = Vec3::from_array(mesh.positions[b.vertex]).as_dvec3();
                        out.positions.push(p.lerp(q, t).as_vec3().to_array());
                        out.positions.len() - 1
                    });
                corners.push(interpolate(a, b, t, vertex)?);
            }
        }
        if corners.len() >= 3 {
            out.faces.push(Face {
                corners,
                material: face.material.clone(),
            });
            sources.push(owners[i].clone());
        } else {
            ensure!(
                plane.bevel.is_none(),
                "E_BEVEL_DEPTH: existing face would disappear"
            );
        }
    }
    let (ring, neighbors) = boundary(&out)?;
    let (material, provenance) = if let Some(pair) = plane.bevel {
        (mesh.faces[pair[0]].material.clone(), pair.to_vec())
    } else {
        let origin = *neighbors.first().context("E_CUT: no neighboring face")?;
        let old = neighbors
            .into_iter()
            .flat_map(|i| sources[i].iter().copied())
            .collect();
        (out.faces[origin].material.clone(), old)
    };
    out.faces.push(out.face(&ring, &material)?);
    sources.push(provenance);
    out.validate(true)?;
    Ok((out, sources))
}

fn execute(mesh: &Mesh, planes: Vec<Plane>) -> Result<Edited> {
    let mut result = mesh.clone();
    let mut owners = (0..mesh.faces.len()).map(|i| vec![i]).collect::<Vec<_>>();
    for plane in planes {
        (result, owners) = clip(&result, &owners, plane)?;
    }
    let mut map = vec![vec![]; mesh.faces.len()];
    for (face, origins) in owners.iter().enumerate() {
        for &source in origins {
            map[source].push(face);
        }
    }
    Ok((result, map))
}

/// Keep normal · position <= offset, close the section with a planar UV cap,
/// and map each input face to its surviving and newly derived faces.
/// The cap inherits the lowest-index adjacent face's material.
pub fn cut(mesh: &Mesh, normal: [f32; 3], offset: f32) -> Result<Edited> {
    let n = DVec3::from_array(normal.map(f64::from));
    ensure!(
        n.is_finite() && n.length() > 0. && offset.is_finite(),
        "E_CUT: invalid plane"
    );
    convex_normals(mesh)?;
    execute(
        mesh,
        vec![Plane {
            normal: n.normalize(),
            offset: f64::from(offset) / n.length(),
            bevel: None,
        }],
    )
}

/// One planar chamfer per selected edge. Distance is measured in metres along
/// both incident faces, perpendicular to the edge. New faces inherit material
/// from their lower-index incident face. Erasing an existing face is rejected.
pub fn bevel_edges(mesh: &Mesh, edges: &[Edge], distance: f32) -> Result<Edited> {
    ensure!(
        !edges.is_empty() && distance.is_finite() && distance > 0.,
        "E_BEVEL_DEPTH: expected positive distance and edges"
    );
    let normals = convex_normals(mesh)?;
    let adj = mesh.adjacency()?;
    let unique = edges
        .iter()
        .map(|&[a, b]| edge(a, b))
        .collect::<BTreeSet<_>>();
    ensure!(unique.len() == edges.len(), "E_SELECTION: repeated edge");
    let mut planes = Vec::new();
    for key in unique {
        let &[a, b] = adj
            .edges
            .get(&key)
            .context("E_SELECTION: unknown edge")?
            .as_slice()
        else {
            anyhow::bail!("E_BEVEL: expected manifold edge")
        };
        let cosine = normals[a].dot(normals[b]);
        ensure!(
            cosine.abs() < 1. - 1e-10,
            "E_BEVEL: coplanar or opposing sides"
        );
        let n = (normals[a] + normals[b]).normalize();
        let shift = f64::from(distance) * ((1. - cosine) * 0.5).sqrt();
        let offset = n.dot(mesh.point(key[0])?) - shift;
        planes.push(Plane {
            normal: n,
            offset,
            bevel: Some([a, b]),
        });
    }
    execute(mesh, planes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{primitive, triangulate};

    fn volume(mesh: &Mesh) -> Result<f64> {
        let mut v = 0.;
        for face in &mesh.faces {
            for tri in triangulate(face, mesh)? {
                let [a, b, c] = tri
                    .map(|i| Vec3::from_array(mesh.positions[face.corners[i].vertex]).as_dvec3());
                v += a.dot(b.cross(c)) / 6.;
            }
        }
        Ok(v)
    }

    #[test]
    fn bevels_all_plate_edges_in_original_index_space() -> Result<()> {
        let mesh = primitive("box", [2., 0.2, 1.], 0, &[])?;
        let mut edges = mesh.adjacency()?.edges.keys().copied().collect::<Vec<_>>();
        let (plate, map) = bevel_edges(&mesh, &edges, 0.03)?;
        plate.validate(true)?;
        assert_eq!(plate.faces.len(), 18);
        assert!(
            map.iter()
                .enumerate()
                .all(|(i, m)| m[0] == i && m.len() == 5)
        );
        assert!(volume(&plate)? < volume(&mesh)?);
        edges.reverse();
        assert_eq!((plate, map), bevel_edges(&mesh, &edges, 0.03)?);
        let original = mesh.clone();
        assert!(bevel_edges(&mesh, &edges, 0.11).is_err());
        assert!(bevel_edges(&mesh, &[[1, 0], [0, 1]], 0.01).is_err());
        assert!(bevel_edges(&mesh, &[[1, 3]], 0.01).is_err());
        assert_eq!(mesh, original);
        Ok(())
    }

    #[test]
    fn bevel_volume_and_boundary_uv() -> Result<()> {
        let mesh = primitive("box", [2.; 3], 0, &[])?;
        let (result, map) = bevel_edges(&mesh, &[[0, 1]], 0.25)?;
        assert_eq!(map[0], [0, 6]);
        assert_eq!(map[2], [2, 6]);
        assert!((volume(&result)? - (8. - 2. * 0.25 * 0.25 / 2.)).abs() < 1e-6);
        assert_eq!(result.faces[1].corners[0].uv, mesh.faces[1].corners[0].uv);
        Ok(())
    }

    #[test]
    fn axial_and_diagonal_cuts_are_capped_and_preserve_seams() -> Result<()> {
        let mut mesh = primitive("box", [2.; 3], 0, &[])?;
        mesh.faces[0].material = "bronze".into();
        let (half, map) = cut(&mesh, [1., 0., 0.], 0.)?;
        half.validate(true)?;
        assert!((volume(&half)? - 4.).abs() < 1e-5);
        assert!(map[3].is_empty());
        assert_eq!(map[0].len(), 2);
        let cap = half.faces.last().unwrap();
        assert_eq!(cap.material, "bronze");
        assert!(cap.corners.iter().all(|c| c.normal == [1., 0., 0.]));
        let floor = &half.faces[map[0][0]];
        assert!(floor.corners.iter().any(|c| c.uv == [0.5, 0.]));
        let seam = floor.corners.iter().find(|c| c.uv == [0.5, 0.]).unwrap();
        assert!(
            cap.corners
                .iter()
                .any(|c| c.vertex == seam.vertex && c.uv != seam.uv)
        );
        let (diagonal, _) = cut(&mesh, [1., 0., 1.], 0.)?;
        diagonal.validate(true)?;
        assert!((volume(&diagonal)? - 4.).abs() < 1e-5);
        let (third, _) = cut(&mesh, [2., 0., 0.], -1.)?;
        assert!((volume(&third)? - 2.).abs() < 1e-5);
        Ok(())
    }

    #[test]
    fn incompatible_regions_do_not_modify_input() -> Result<()> {
        let concave = primitive(
            "profile.extrude",
            [2., 1., 2.],
            0,
            &[[0., 0.], [2., 0.], [2., 1.], [1., 1.], [1., 2.], [0., 2.]],
        )?;
        let old = concave.clone();
        assert!(cut(&concave, [1., 0., 0.], 0.).is_err());
        assert_eq!(old, concave);
        let plane = primitive("plane", [1., 0., 1.], 0, &[])?;
        assert!(cut(&plane, [1., 0., 0.], 0.).is_err());
        let cube = primitive("box", [1.; 3], 0, &[])?;
        assert!(cut(&cube, [0.; 3], 0.).is_err());
        assert!(cut(&cube, [1., 0., 0.], 0.5).is_err());
        Ok(())
    }
}
