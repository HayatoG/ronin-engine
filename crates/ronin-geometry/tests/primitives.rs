use anyhow::Result;
use glam::Vec3;
use ronin_geometry::{Mesh, edge, primitive, triangulate};

fn volume(mesh: &Mesh) -> Result<f64> {
    let mut sum = 0.;
    for face in &mesh.faces {
        let triangles = triangulate(face, mesh)?;
        assert_eq!(triangles.len(), face.corners.len() - 2);
        for tri in triangles {
            let [a, b, c] =
                tri.map(|i| Vec3::from_array(mesh.positions[face.corners[i].vertex]).as_dvec3());
            let n = Vec3::from_array(face.corners[tri[0]].normal).as_dvec3();
            assert!((b - a).cross(c - a).dot(n) > 0.);
            sum += a.dot(b.cross(c)) / 6.;
        }
    }
    Ok(sum)
}

#[test]
fn all_solids_outward_and_centered() -> Result<()> {
    for (kind, segments) in [
        ("box", 0),
        ("cylinder", 3),
        ("cylinder", 12),
        ("sphere", 3),
        ("sphere", 9),
        ("sphere", 16),
    ] {
        let mesh = primitive(kind, [2., 3., 4.], segments, &[])?;
        mesh.validate(true)?;
        let a = mesh.adjacency()?;
        assert_eq!(a.component(0)?.len(), mesh.faces.len());
        assert_eq!(mesh.positions.len() + mesh.faces.len(), a.edges.len() + 2);
        for (i, extent) in [1., 1.5, 2.].into_iter().enumerate() {
            let min = mesh
                .positions
                .iter()
                .map(|p| p[i])
                .fold(f32::INFINITY, f32::min);
            let max = mesh
                .positions
                .iter()
                .map(|p| p[i])
                .fold(f32::NEG_INFINITY, f32::max);
            assert_eq!([min, max], [-extent, extent]);
        }
        let measured = volume(&mesh)?;
        assert!(measured > 0.);
        if kind == "box" {
            assert!((measured - 24.).abs() < 1e-5);
        }
    }
    Ok(())
}

#[test]
fn plane_open_and_seams_preserved() -> Result<()> {
    let plane = primitive("plane", [2., 0., 2.], 0, &[])?;
    plane.validate(false)?;
    let report = plane.diagnose();
    assert_eq!(report.boundary_edges.len(), 4);
    assert!(
        report
            .unchecked
            .contains(&"inter_face_intersections".into())
    );
    assert!(plane.validate(true).is_err());
    assert!(plane.faces[0].corners[0].normal[1] > 0.);
    let cube = primitive("box", [1.; 3], 0, &[])?;
    let adj = cube.adjacency()?;
    assert_eq!(adj.edges[&edge(1, 0)], vec![0, 2]);
    let pos = 1;
    let corners: Vec<_> = cube
        .faces
        .iter()
        .flat_map(|face| &face.corners)
        .filter(|c| c.vertex == pos)
        .collect();
    assert_eq!(corners.len(), 3);
    assert_ne!(corners[0].normal, corners[1].normal);
    assert!(corners.iter().any(|c| c.uv != corners[0].uv));
    Ok(())
}

#[test]
fn concave_profile_keeps_volume_winding_and_local_corner_indices() -> Result<()> {
    let mut l = vec![[1., 1.], [3., 1.], [3., 2.], [2., 2.], [2., 3.], [1., 3.]];
    for _ in 0..2 {
        let mesh = primitive("profile.extrude", [2., 4., 2.], 0, &l)?;
        mesh.validate(true)?;
        assert!((volume(&mesh)? - 12.).abs() < 1e-6);
        let cap = &mesh.faces[1];
        assert!(cap.corners.iter().all(|c| c.vertex >= 6));
        assert!(triangulate(cap, &mesh)?.iter().flatten().all(|&i| i < 6));
        l.reverse();
    }
    Ok(())
}

#[test]
fn rejects_crossings_multiple_rings_and_unbounded_expansions() {
    let crossed = [[0., 0.], [1., 1.], [0., 1.], [1., 0.]];
    assert!(
        primitive("profile.extrude", [1.; 3], 0, &crossed)
            .unwrap_err()
            .to_string()
            .starts_with("E_SELF_INTERSECTION")
    );
    let hole = [
        [0., 0.],
        [2., 0.],
        [2., 2.],
        [0., 2.],
        [0., 0.],
        [0.5, 0.5],
        [1., 0.5],
        [1., 1.],
    ];
    assert!(primitive("profile.extrude", [1.; 3], 0, &hole).is_err());
    assert!(primitive("box", [f32::NAN; 3], 0, &[]).is_err());
    assert!(primitive("cylinder", [1.; 3], 2, &[]).is_err());
    for count in [usize::MAX, 4096] {
        assert!(primitive("sphere", [1.; 3], count, &[]).is_err());
    }
}

#[test]
fn damaged_topology_has_actionable_diagnostics() -> Result<()> {
    let cube = primitive("box", [1.; 3], 0, &[])?;
    let mut broken = cube.clone();
    broken.faces[0].corners.reverse();
    broken.positions.push([0.; 3]);
    let report = broken.diagnose();
    assert_eq!(report.loose_vertices, vec![8]);
    assert_eq!(report.inconsistent_winding.len(), 4);
    assert_eq!(report.inverted_normals, vec![0]);
    let mut broken = cube.clone();
    broken.faces.push(cube.faces[0].clone());
    assert_eq!(broken.diagnose().non_manifold_edges.len(), 4);
    broken.faces[0].corners[0].vertex = usize::MAX;
    assert_eq!(broken.diagnose().invalid_faces, vec![0]);
    assert!(broken.validate(true).is_err());
    let mut inward = cube;
    for face in &mut inward.faces {
        face.corners.reverse();
        for c in &mut face.corners {
            c.normal = c.normal.map(|v| -v);
        }
    }
    assert_eq!(inward.diagnose().inverted_components, vec![0]);
    Ok(())
}
