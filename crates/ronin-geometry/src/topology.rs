use crate::{Face, Mesh, polygon};
use anyhow::{Result, ensure};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Edge = [usize; 2];

pub fn edge(a: usize, b: usize) -> Edge {
    [a.min(b), a.max(b)]
}

fn boundary(face: &Face) -> impl Iterator<Item = (usize, usize)> {
    let indices = face.corners.iter().map(|c| c.vertex);
    indices.clone().zip(indices.cycle().skip(1))
}

#[derive(Clone, Debug)]
pub struct Adjacency {
    pub edges: BTreeMap<Edge, Vec<usize>>,
    pub vertex_faces: Vec<Vec<usize>>,
    /// Neighbors across manifold edges only.
    pub neighbors: Vec<Vec<usize>>,
}

impl Adjacency {
    pub fn component(&self, seed: usize) -> Result<BTreeSet<usize>> {
        ensure!(seed < self.neighbors.len(), "E_INDEX: missing face");
        let mut stack = vec![seed];
        let mut result = BTreeSet::new();
        while let Some(f) = stack.pop() {
            if result.insert(f) {
                stack.extend(&self.neighbors[f]);
            }
        }
        Ok(result)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Diagnostics {
    pub empty: bool,
    pub invalid_positions: Vec<usize>,
    pub invalid_faces: Vec<usize>,
    pub degenerate_faces: Vec<usize>,
    pub nonplanar_faces: Vec<usize>,
    pub self_intersecting_faces: Vec<usize>,
    pub invalid_attributes: Vec<usize>,
    pub inverted_normals: Vec<usize>,
    pub loose_vertices: Vec<usize>,
    pub boundary_edges: Vec<Edge>,
    pub non_manifold_edges: Vec<Edge>,
    pub non_manifold_vertices: Vec<usize>,
    pub inconsistent_winding: Vec<Edge>,
    pub inverted_components: Vec<usize>,
    pub unchecked: Vec<String>,
}

impl Diagnostics {
    pub fn valid_for(&self, closed: bool) -> bool {
        !self.empty
            && self.invalid_positions.is_empty()
            && self.invalid_faces.is_empty()
            && self.degenerate_faces.is_empty()
            && self.nonplanar_faces.is_empty()
            && self.self_intersecting_faces.is_empty()
            && self.invalid_attributes.is_empty()
            && self.inverted_normals.is_empty()
            && self.loose_vertices.is_empty()
            && (!closed || self.boundary_edges.is_empty())
            && self.non_manifold_edges.is_empty()
            && self.non_manifold_vertices.is_empty()
            && self.inconsistent_winding.is_empty()
            && self.inverted_components.is_empty()
    }

    fn check_face(&mut self, mesh: &Mesh, i: usize, face: &Face) {
        if let Err(e) = polygon::triangulate(face, mesh) {
            match e.to_string().split(':').next() {
                Some("E_SELF_INTERSECTION") => self.self_intersecting_faces.push(i),
                Some("E_NON_PLANAR") => self.nonplanar_faces.push(i),
                Some("E_DEGENERATE") => self.degenerate_faces.push(i),
                _ => self.invalid_faces.push(i),
            }
            return;
        }
        let Ok(points) = polygon::points(mesh, face.corners.iter().map(|c| c.vertex)) else {
            return;
        };
        let Ok(n) = polygon::normal(&points) else {
            return;
        };
        if face.corners.iter().any(|c| {
            let t = Vec3::new(c.tangent[0], c.tangent[1], c.tangent[2]);
            let n = Vec3::from_array(c.normal);
            !n.is_normalized()
                || !t.is_normalized()
                || n.dot(t).abs() > 1e-4
                || c.tangent[3].abs() != 1.
                || !c.uv.iter().all(|x| x.is_finite())
        }) {
            self.invalid_attributes.push(i);
        }
        if face
            .corners
            .iter()
            .any(|c| Vec3::from_array(c.normal).as_dvec3().dot(n) <= 0.)
        {
            self.inverted_normals.push(i);
        }
    }
}

impl Mesh {
    pub fn adjacency(&self) -> Result<Adjacency> {
        let mut out = Adjacency {
            edges: BTreeMap::new(),
            vertex_faces: vec![vec![]; self.positions.len()],
            neighbors: vec![vec![]; self.faces.len()],
        };
        for (i, face) in self.faces.iter().enumerate() {
            for (a, b) in boundary(face) {
                ensure!(
                    a < self.positions.len() && b < self.positions.len(),
                    "E_INDEX: face {i}"
                );
                out.vertex_faces[a].push(i);
                out.edges.entry(edge(a, b)).or_default().push(i);
            }
        }
        for faces in out.edges.values() {
            if let &[a, b] = faces.as_slice() {
                out.neighbors[a].push(b);
                out.neighbors[b].push(a);
            }
        }
        Ok(out)
    }

    /// Check each ring and each edge. Intersections between different 3D
    /// faces are explicitly outside the coverage of this local analysis.
    pub fn diagnose(&self) -> Diagnostics {
        let mut report = Diagnostics {
            empty: self.faces.is_empty(),
            unchecked: vec!["inter_face_intersections".into()],
            ..Default::default()
        };
        for (i, p) in self.positions.iter().enumerate() {
            if !Vec3::from_array(*p).is_finite() {
                report.invalid_positions.push(i);
            }
        }
        for (i, face) in self.faces.iter().enumerate() {
            report.check_face(self, i, face);
        }
        let Ok(adj) = self.adjacency() else {
            report.unchecked.push("adjacency".into());
            return report;
        };
        let mut fan = vec![vec![]; self.positions.len()];
        for (&e, faces) in &adj.edges {
            match faces.as_slice() {
                [_] => report.boundary_edges.push(e),
                &[a, b] => {
                    let forward = |i: usize| boundary(&self.faces[i]).any(|(v, w)| [v, w] == e);
                    if forward(a) == forward(b) {
                        report.inconsistent_winding.push(e);
                    }
                    for v in e {
                        fan[v].push((a, b));
                    }
                }
                _ => report.non_manifold_edges.push(e),
            }
        }
        // A bow-tie vertex has disjoint face fans even if no edge has more
        // than two incident faces.
        for (v, faces) in adj.vertex_faces.iter().enumerate() {
            let Some(&first) = faces.first() else {
                report.loose_vertices.push(v);
                continue;
            };
            let mut seen = BTreeSet::from([first]);
            loop {
                let size = seen.len();
                for &(a, b) in &fan[v] {
                    if seen.contains(&a) {
                        seen.insert(b);
                    }
                    if seen.contains(&b) {
                        seen.insert(a);
                    }
                }
                if size == seen.len() {
                    break;
                }
            }
            if seen.len() != faces.len() {
                report.non_manifold_vertices.push(v);
            }
        }
        if report.valid_for(true) {
            let mut pending: BTreeSet<_> = (0..self.faces.len()).collect();
            while let Some(&seed) = pending.first() {
                let Ok(component) = adj.component(seed) else {
                    break;
                };
                let base = self.faces[seed].corners[0].vertex;
                let origin = Vec3::from_array(self.positions[base]).as_dvec3();
                let mut volume = 0.;
                for i in component {
                    pending.remove(&i);
                    let face = &self.faces[i];
                    let at = |v| Vec3::from_array(self.positions[v]).as_dvec3() - origin;
                    let a = at(face.corners[0].vertex);
                    for pair in face.corners[1..].windows(2) {
                        volume += a.dot(at(pair[0].vertex).cross(at(pair[1].vertex)));
                    }
                }
                if volume <= 0. {
                    report.inverted_components.push(seed);
                }
            }
        } else {
            report.unchecked.push("closed_component_volume".into());
        }
        report
    }

    pub fn validate(&self, closed: bool) -> Result<()> {
        ensure!(!self.faces.is_empty(), "E_GEOMETRY: empty mesh");
        let report = self.diagnose();
        ensure!(
            report.valid_for(closed),
            "E_GEOMETRY: invalid mesh {report:?}"
        );
        Ok(())
    }
}
