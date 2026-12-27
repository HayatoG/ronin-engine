//! Non-destructive local changes made to a private topology generation.
use anyhow::{Context, Result, ensure};
use glam::DVec3;
use ronin_document::recipe::{Modifier, Selection};
use ronin_geometry::{Mesh, edge, triangulate};
use serde_json::{Value, json};
use std::collections::BTreeSet;
type Map = Vec<Vec<usize>>;
fn current(map: &Map, i: usize) -> Result<usize> {
    let targets = map.get(i).context("E_SELECTION: face outside source")?;
    ensure!(
        targets.len() == 1,
        "E_AMBIGUOUS_SELECTION: face {i} has {} descendants",
        targets.len()
    );
    Ok(targets[0])
}

fn face_selection(mesh: &Mesh, sel: &Selection, map: &Map) -> Result<Vec<usize>> {
    let indices: Vec<_> = match sel {
        Selection::Faces { indices } => indices
            .iter()
            .map(|&i| current(map, i))
            .collect::<Result<_>>()?,
        Selection::Component { face } => mesh
            .adjacency()?
            .component(current(map, *face)?)?
            .into_iter()
            .collect(),
        Selection::Edge { vertices: [a, b] } => {
            ensure!(unchanged(map), "E_AMBIGUOUS_SELECTION: refresh edge IDs");
            mesh.adjacency()?
                .edges
                .get(&edge(*a, *b))
                .context("E_SELECTION: no edge")?
                .clone()
        }
        Selection::Material { name } => mesh
            .faces
            .iter()
            .enumerate()
            .filter(|(_, f)| &f.material == name)
            .map(|(i, _)| i)
            .collect(),
        Selection::Region { min, max } => {
            ensure!((0..3).all(|k| min[k] <= max[k]), "E_SELECTION: bounds");
            mesh.faces
                .iter()
                .enumerate()
                .filter(|(_, f)| {
                    f.corners.iter().all(|c| {
                        let p = mesh.positions[c.vertex];
                        (0..3).all(|k| p[k] >= min[k] && p[k] <= max[k])
                    })
                })
                .map(|(i, _)| i)
                .collect()
        }
        Selection::Normal { axis, cos_min } => {
            ensure!((-1.0..=1.0).contains(cos_min), "E_SELECTION: cosine");
            let dir = glam::Vec3::from_array(*axis)
                .try_normalize()
                .context("E_SELECTION: zero axis")?;
            mesh.faces
                .iter()
                .enumerate()
                .filter(|(_, f)| glam::Vec3::from_array(f.corners[0].normal).dot(dir) >= *cos_min)
                .map(|(i, _)| i)
                .collect()
        }
        Selection::All => (0..mesh.faces.len()).collect(),
    };
    ensure!(
        indices.iter().collect::<BTreeSet<_>>().len() == indices.len(),
        "E_SELECTION: repeated face"
    );
    Ok(indices)
}

fn unchanged(map: &Map) -> bool {
    map.iter().enumerate().all(|(i, v)| v.as_slice() == [i])
}
fn identity(mesh: &Mesh) -> Map {
    (0..mesh.faces.len()).map(|i| vec![i]).collect()
}

pub fn measure(mesh: &Mesh, selection: &Selection) -> Result<Value> {
    let faces = face_selection(mesh, selection, &identity(mesh))?;
    let mut area = 0.;
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for &i in &faces {
        let face = &mesh.faces[i];
        for t in triangulate(face, mesh)? {
            let [a, b, c] = t.map(|j| {
                let p = glam::Vec3::from_array(mesh.positions[face.corners[j].vertex]).as_dvec3();
                min = min.min(p);
                max = max.max(p);
                p
            });
            area += (b - a).cross(c - a).length() * 0.5;
        }
    }
    Ok(
        json!({"count":faces.len(),"preview":faces.iter().take(64).collect::<Vec<_>>(),"area_m2":area,
        "bounds":(!faces.is_empty()).then(||[min.to_array(),max.to_array()])}),
    )
}

pub fn apply(mut mesh: Mesh, steps: &[Modifier]) -> Result<(Mesh, Map)> {
    ensure!(steps.len() <= 256, "E_LIMIT: modifier count");
    let mut map = identity(&mesh);
    for step in steps {
        let resolve = |s, expected: usize| -> Result<Vec<usize>> {
            let f = face_selection(&mesh, s, &map)?;
            ensure!(
                !f.is_empty() && f.len() == expected,
                "E_SELECTION: expected {expected} faces, found {}",
                f.len()
            );
            Ok(f)
        };
        let (candidate, links) = match step {
            Modifier::ProjectUv {
                mode,
                expected,
                exclusive,
            } => {
                ensure!(
                    *expected == mesh.faces.len(),
                    "E_SELECTION: face count changed"
                );
                ronin_geometry::uv::project(&mut mesh, mode)?;
                ronin_geometry::uv::tangents(&mut mesh)?;
                let report = ronin_geometry::uv::diagnose(&mesh)?;
                ensure!(
                    report.degenerate_faces.is_empty()
                        && (!*exclusive || report.overlapping_faces.is_empty()),
                    "E_UV: invalid or overlapping islands"
                );
                continue;
            }
            Modifier::ExtrudeFaces {
                selection,
                expected,
                distance,
            } => ronin_geometry::region::extrude_faces(
                &mesh,
                &resolve(selection, *expected)?,
                *distance,
            )?,
            Modifier::Inset {
                selection,
                expected,
                distance,
            } => ronin_geometry::region::inset(&mesh, &resolve(selection, *expected)?, *distance)?,
            Modifier::BevelEdges {
                edges,
                expected,
                distance,
            } => {
                ensure!(
                    unchanged(&map),
                    "E_AMBIGUOUS_SELECTION: stale edge selection"
                );
                ensure!(
                    edges.len() == *expected && *expected > 0,
                    "E_SELECTION: edge count"
                );
                ronin_geometry::clip::bevel_edges(&mesh, edges, *distance)?
            }
            Modifier::Cut {
                normal,
                offset,
                expected,
            } => {
                ensure!(
                    mesh.faces.len() == *expected,
                    "E_SELECTION: face count changed"
                );
                ronin_geometry::clip::cut(&mesh, *normal, *offset)?
            }
            Modifier::AssignMaterial {
                selection,
                expected,
                material,
            } => {
                for i in resolve(selection, *expected)? {
                    mesh.faces[i].material = material.clone();
                }
                continue;
            }
        };
        candidate.validate(true)?;
        ensure!(
            links.len() == mesh.faces.len(),
            "E_INTERNAL: topology map length"
        );
        for old in &mut map {
            let mut next = BTreeSet::new();
            for &i in old.iter() {
                next.extend(
                    links
                        .get(i)
                        .context("E_INTERNAL: missing map")?
                        .iter()
                        .copied(),
                );
            }
            *old = next.into_iter().collect();
        }
        mesh = candidate;
    }
    Ok((mesh, map))
}
