//! Conservative endpoint collapses on indexed rigid primitives. No welding.
//! Measurements are in mesh-local metres. See docs/lod.md for sampling limits.
use anyhow::{Result, ensure};
use glam::{DVec2, DVec3};
use ronin_asset::{Bounds, Mesh, Primitive};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

thread_local! {static CALLS:std::cell::Cell<u64>=const{std::cell::Cell::new(0)};}
pub fn calls_on_thread() -> u64 {
    CALLS.get()
}

const MAX_TRIS: usize = 4096;
const MAX_PASSES: usize = 8;
const MAX_DEGREE: usize = 24;
const SAMPLES_PER_SIDE: usize = 384;
const RES: usize = 96;
const MAX_PIXEL_TESTS: usize = 4_000_000;
type Tri = [u32; 3];
type Surface = [DVec3; 3];

fn position(p: &Primitive, vertex: u32) -> DVec3 {
    DVec3::from(p.positions[vertex as usize].map(f64::from))
}

fn edge(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn corners(p: &Primitive) -> usize {
    if p.indices.is_empty() {
        p.positions.len()
    } else {
        p.indices.len()
    }
}

fn triangles(p: &Primitive) -> impl Iterator<Item = Tri> + '_ {
    (0..corners(p)).step_by(3).map(|start| {
        std::array::from_fn(|i| {
            let k = start + i;
            if p.indices.is_empty() {
                k as u32
            } else {
                p.indices[k]
            }
        })
    })
}

fn normal([a, b, c]: Surface) -> DVec3 {
    (b - a).cross(c - a)
}

fn marked(mesh: &Mesh, locks: &[(usize, u32, u32)]) -> Result<BTreeSet<(usize, u32)>> {
    ensure!(locks.len() <= 5_000_000, "E_LIMIT: LOD locks");
    let mut missing = BTreeSet::new();
    let mut pins = BTreeSet::new();
    for &(i, a, b) in locks {
        ensure!(
            i < mesh.primitives.len() && a != b,
            "E_LOD_EDGE: invalid lock"
        );
        missing.insert((i, edge(a, b)));
        pins.extend([(i, a), (i, b)]);
    }
    for (i, p) in mesh.primitives.iter().enumerate() {
        let n = p.positions.len();
        ensure!(
            n > 0
                && n <= u32::MAX as usize
                && corners(p).is_multiple_of(3)
                && p.indices.iter().all(|&v| (v as usize) < n)
                && [p.normals.len(), p.uvs.len(), p.tangents.len()]
                    .into_iter()
                    .all(|k| k == 0 || k == n)
                && p.extra_uvs.iter().all(|s| s.len() == n),
            "E_LOD_INPUT: invalid primitive {i}"
        );
        if !missing.is_empty() {
            for [a, b, c] in triangles(p) {
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    missing.remove(&(i, edge(u, v)));
                }
            }
        }
    }
    ensure!(missing.is_empty(), "E_LOD_EDGE: unknown edge");
    Ok(pins)
}

// Split corners (UV/normal seams, material splits) and coincident shells share
// positions but deliberately retain different identities. Never remove them.
fn protect_splits(mesh: &Mesh, pins: &mut BTreeSet<(usize, u32)>) {
    let mut first = BTreeMap::new();
    for (i, p) in mesh.primitives.iter().enumerate() {
        for (v, pos) in p.positions.iter().enumerate() {
            let key = pos.map(|x| if x == 0. { 0 } else { x.to_bits() });
            let here = (i, v as u32);
            if let Some(prev) = first.insert(key, here) {
                pins.extend([prev, here]);
            }
        }
    }
}

struct Ring {
    neighbors: Vec<u32>,
    faces: Vec<usize>,
    pinned: bool,
}

fn adjacency(
    p: &Primitive,
    index: usize,
    pins: &BTreeSet<(usize, u32)>,
    tris: &[Tri],
) -> Vec<Ring> {
    let mut rings: Vec<_> = (0..p.positions.len())
        .map(|v| Ring {
            neighbors: vec![],
            faces: vec![],
            pinned: pins.contains(&(index, v as u32)),
        })
        .collect();
    let mut edges = BTreeMap::<_, Vec<_>>::new();
    let mut normals = vec![];
    for (i, &[a, b, c]) in tris.iter().enumerate() {
        normals.push(normal([a, b, c].map(|v| position(p, v))).normalize_or_zero());
        for (u, v) in [(a, b), (b, c), (c, a)] {
            rings[u as usize].faces.push(i);
            edges.entry(edge(u, v)).or_default().push((i, u < v));
        }
    }
    for ((a, b), uses) in edges {
        let smooth = matches!(uses.as_slice(), &[(f,d),(g,e)]
            if d != e && normals[f].dot(normals[g]) >= std::f64::consts::FRAC_1_SQRT_2);
        for (v, n) in [(a, b), (b, a)] {
            let r = &mut rings[v as usize];
            r.neighbors.push(n);
            r.pinned |= !smooth;
        }
    }
    rings
}

fn uv_valid(p: &Primitive, old: Tri, new: Tri) -> bool {
    std::iter::once(&p.uvs)
        .chain(&p.extra_uvs)
        .filter(|s| !s.is_empty())
        .all(|uv| {
            let area = |t: Tri| {
                let [a, b, c] = t.map(|v| DVec2::from(uv[v as usize].map(f64::from)));
                (b - a).perp_dot(c - a)
            };
            let a = area(old);
            let b = area(new);
            a * b > 0. || (a == 0. && b == 0.)
        })
}

// A valid interior vertex has one closed fan. Reject two shells touching at
// one point, even when every incident edge individually has two uses.
fn closed_fan(r: &Ring, tris: &[Tri], from: u32) -> bool {
    if r.neighbors.len() != r.faces.len() || r.faces.len() < 3 {
        return false;
    }
    let mut next = BTreeMap::new();
    for &f in &r.faces {
        let t = tris[f];
        let k = t.iter().position(|&v| v == from).unwrap();
        next.insert(t[(k + 1) % 3], t[(k + 2) % 3]);
    }
    let start = r.neighbors[0];
    let mut v = start;
    for _ in &r.faces {
        let Some(n) = next.remove(&v) else {
            return false;
        };
        v = n;
    }
    v == start
}

// A collapse removes exactly two triangles. The link test prevents handles
// and duplicate edges. Reject mirrored faces and folds in every UV set.
fn cost(p: &Primitive, tris: &[Tri], rings: &[Ring], from: u32, to: u32) -> Option<f64> {
    let src = &rings[from as usize];
    let dst = &rings[to as usize];
    if dst.neighbors.len() > MAX_DEGREE
        || src
            .neighbors
            .iter()
            .filter(|v| dst.neighbors.contains(v))
            .count()
            != 2
    {
        return None;
    }
    if !p.tangents.is_empty() && p.tangents[from as usize][3] != p.tangents[to as usize][3] {
        return None;
    }
    let displacement = position(p, to) - position(p, from);
    let mut error = 0f64;
    for &f in &src.faces {
        let old = tris[f];
        if old.contains(&to) {
            continue;
        }
        let new = old.map(|v| if v == from { to } else { v });
        if dst
            .faces
            .iter()
            .any(|&g| new.iter().all(|v| tris[g].contains(v)))
            || !uv_valid(p, old, new)
        {
            return None;
        }
        let dir = |t: Tri| normal(t.map(|v| position(p, v))).normalize_or_zero();
        let n = dir(old);
        if n.dot(dir(new)) < std::f64::consts::FRAC_1_SQRT_2 {
            return None;
        }
        error = error.max(displacement.dot(n).abs());
    }
    Some(error)
}

fn reduce(
    p: &mut Primitive,
    index: usize,
    pins: &BTreeSet<(usize, u32)>,
    remaining: &mut usize,
    tolerance: f64,
) -> &'static str {
    if p.indices.is_empty() {
        return "unindexed";
    }
    let mut tris: Vec<_> = triangles(p).collect();
    if tris
        .iter()
        .any(|&t| normal(t.map(|v| position(p, v))).length_squared() == 0.)
    {
        return "degenerate";
    }
    let original = tris.len();
    let mut reason = "pass_limit";
    for _ in 0..MAX_PASSES {
        if *remaining < 2 {
            reason = "triangle_granularity";
            break;
        }
        let rings = adjacency(p, index, pins, &tris);
        let mut choices = vec![];
        let mut over = false;
        for (i, r) in rings.iter().enumerate() {
            let from = i as u32;
            if r.pinned || r.faces.len() > MAX_DEGREE || !closed_fan(r, &tris, from) {
                continue;
            }
            for &to in &r.neighbors {
                if let Some(d) = cost(p, &tris, &rings, from, to) {
                    if d > tolerance {
                        over = true;
                        continue;
                    }
                    choices.push((
                        d,
                        position(p, from).distance_squared(position(p, to)),
                        from,
                        to,
                    ));
                }
            }
        }
        if choices.is_empty() {
            reason = if over {
                "geometric_limit"
            } else {
                "protected_topology"
            };
            break;
        }
        choices.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
        // Disjoint one-rings keep all candidate tests valid throughout this pass.
        let mut busy = vec![false; rings.len()];
        for (_, _, from, to) in choices {
            if *remaining < 2 {
                break;
            }
            let r = &rings[from as usize];
            if busy[from as usize] || r.neighbors.iter().any(|&v| busy[v as usize]) {
                continue;
            }
            busy[from as usize] = true;
            for &v in &r.neighbors {
                busy[v as usize] = true;
            }
            for &f in &r.faces {
                tris[f] = tris[f].map(|v| if v == from { to } else { v });
            }
            *remaining -= 2;
        }
        tris.retain(|&[a, b, c]| a != b && a != c && b != c);
    }
    if tris.len() != original {
        let mut used = vec![false; p.positions.len()];
        for &v in tris.iter().flatten() {
            used[v as usize] = true;
        }
        let mut remap = vec![0; used.len()];
        let mut next = 0;
        for (i, &keep) in used.iter().enumerate() {
            if keep {
                remap[i] = next;
                next += 1;
            }
        }
        fn compact<T>(items: &mut Vec<T>, used: &[bool]) {
            let mut i = 0;
            items.retain(|_| {
                i += 1;
                used[i - 1]
            });
        }
        compact(&mut p.positions, &used);
        compact(&mut p.normals, &used);
        compact(&mut p.tangents, &used);
        compact(&mut p.uvs, &used);
        for uv in &mut p.extra_uvs {
            compact(uv, &used);
        }
        p.indices = tris
            .into_iter()
            .flatten()
            .map(|v| remap[v as usize])
            .collect();
    }
    reason
}

fn surface(mesh: &Mesh) -> Vec<Surface> {
    mesh.primitives
        .iter()
        .flat_map(|p| triangles(p).map(|t| t.map(|v| position(p, v))))
        .collect()
}

fn distance_squared(q: DVec3, t: Surface) -> f64 {
    let [a, b, c] = t;
    let n = normal(t);
    let mut closest = f64::INFINITY;
    let mut inside = n.length_squared() > 0.;
    for (u, v) in [(a, b), (b, c), (c, a)] {
        let d = v - u;
        inside &= d.cross(q - u).dot(n) >= 0.;
        let s = if d.length_squared() == 0. {
            0.
        } else {
            ((q - u).dot(d) / d.length_squared()).clamp(0., 1.)
        };
        closest = closest.min((q - u - d * s).length_squared());
    }
    if inside {
        (q - a).dot(n).powi(2) / n.length_squared()
    } else {
        closest
    }
}

// Directed sampled surface distance. Use evenly spaced triangles in index
// order and test all corners + centroid of every selected triangle.
fn directed(a: &[Surface], b: &[Surface]) -> (usize, f64) {
    let mut error = 0f64;
    let count = a.len().min(SAMPLES_PER_SIDE / 4);
    for k in 0..count {
        let [x, y, z] = a[(2 * k + 1) * a.len() / (2 * count)];
        for q in [x, y, z, (x + y + z) / 3.] {
            let mut d = f64::INFINITY;
            for &t in b {
                d = d.min(distance_squared(q, t));
                if d == 0. {
                    break;
                }
            }
            error = error.max(d);
        }
    }
    (count * 4, error.sqrt())
}

fn mask(
    tris: &[Surface],
    project: impl Fn(DVec3) -> DVec2,
    budget: &mut usize,
) -> Option<Vec<bool>> {
    let mut out = vec![false; RES * RES];
    for &t in tris {
        let [a, b, c] = t.map(&project);
        let area = (b - a).perp_dot(c - a);
        if area.abs() < 1e-12 {
            continue;
        }
        let lo = a.min(b).min(c).floor().max(DVec2::ZERO).as_usizevec2();
        let hi = a
            .max(b)
            .max(c)
            .ceil()
            .min(DVec2::splat(RES as f64))
            .as_usizevec2();
        *budget = budget.checked_sub((hi.x - lo.x) * (hi.y - lo.y))?;
        for y in lo.y..hi.y {
            for x in lo.x..hi.x {
                let q = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                if [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|&(u, v)| (v - u).perp_dot(q - u) * area.signum() >= -1e-10)
                {
                    out[y * RES + x] = true;
                }
            }
        }
    }
    Some(out)
}

fn silhouette(a: &[Surface], b: &[Surface]) -> Option<f64> {
    let mut error = 0f64;
    let mut budget = MAX_PIXEL_TESTS;
    for (right, up) in [
        (DVec3::X, DVec3::Y),
        (DVec3::Z, DVec3::Y),
        (DVec3::X, DVec3::Z),
        (
            DVec3::new(1., 0., -1.).normalize(),
            DVec3::new(-1., 2., -1.).normalize(),
        ),
    ] {
        let ortho = |v: DVec3| DVec2::new(right.dot(v), up.dot(v));
        let mut lo = DVec2::splat(f64::INFINITY);
        let mut hi = -lo;
        for &v in a.iter().chain(b).flatten() {
            let p = ortho(v);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let extent = (hi - lo).max_element();
        if extent == 0. {
            continue;
        }
        let project = |v| {
            (ortho(v) - (hi + lo) * 0.5) * ((RES - 2) as f64 / extent)
                + DVec2::splat(RES as f64 * 0.5)
        };
        let src = mask(a, project, &mut budget)?;
        let dst = mask(b, project, &mut budget)?;
        let mut different = 0;
        let mut union = 0;
        for (x, y) in src.into_iter().zip(dst) {
            different += usize::from(x != y);
            union += usize::from(x || y);
        }
        error = error.max(different as f64 / union.max(1) as f64);
    }
    Some(error)
}

#[derive(Default)]
struct Metrics {
    forward: (usize, f64),
    reverse: (usize, f64),
    silhouette: f64,
    delta: f64,
}

fn measure(a: &Mesh, b: &Mesh, initial: Bounds, updated: Bounds) -> Option<Metrics> {
    let before = surface(a);
    let after = surface(b);
    let silhouette = silhouette(&before, &after)?;
    let delta = [(initial.min, updated.min), (initial.max, updated.max)]
        .into_iter()
        .map(|(x, y)| {
            (DVec3::from(x.map(f64::from)) - DVec3::from(y.map(f64::from)))
                .abs()
                .max_element()
        })
        .fold(0., f64::max);
    Some(Metrics {
        forward: directed(&before, &after),
        reverse: directed(&after, &before),
        silhouette,
        delta,
    })
}

/// Simplify each rigid primitive without merging primitives, moving retained
/// vertices or crossing split corners. Marked edges use original vertex IDs.
/// Returns an unchanged clone if the candidate exceeds any requested limit.
pub fn simplify(
    mesh: &Mesh,
    ratio: f32,
    max_error_m: f32,
    max_silhouette: f32,
    locked: &[(usize, u32, u32)],
) -> Result<(Mesh, Value)> {
    ensure!(
        ratio > 0.
            && ratio <= 1.
            && max_error_m.is_finite()
            && max_error_m >= 0.
            && (0.0..=1.).contains(&max_silhouette),
        "E_LOD_LIMIT: invalid profile"
    );
    CALLS.set(CALLS.get() + 1);
    let mut pins = marked(mesh, locked)?;
    let before = mesh.bounds()?;
    let n = mesh
        .primitives
        .iter()
        .map(|p| corners(p) / 3)
        .sum::<usize>();
    let vertices = mesh
        .primitives
        .iter()
        .map(|p| p.positions.len())
        .sum::<usize>();
    let target = (n as f32 * ratio).ceil() as usize;
    let target = target.clamp(1, n);
    let mut result = mesh.clone();
    let mut after = before;
    let mut metrics = Metrics::default();
    let mut rejected = Value::Null;
    let mut reason = if n == target {
        "target_reached"
    } else if mesh
        .primitives
        .iter()
        .any(|p| !p.influences.is_empty() || !p.morphs.is_empty())
    {
        "deformable"
    } else if n > MAX_TRIS
        || vertices > MAX_TRIS * 3
        || mesh.primitives.iter().any(|p| p.extra_uvs.len() > 7)
    {
        "work_limit"
    } else {
        ""
    };
    if reason.is_empty() {
        protect_splits(mesh, &mut pins);
        let mut remaining = n - target;
        for (i, p) in result.primitives.iter_mut().enumerate() {
            reason = reduce(p, i, &pins, &mut remaining, max_error_m.into());
            if remaining == 0 {
                reason = "target_reached";
                break;
            }
        }
        if remaining < n - target {
            after = result.bounds()?;
            let failure = if let Some(m) = measure(mesh, &result, before, after) {
                metrics = m;
                if metrics.forward.1.max(metrics.reverse.1) > f64::from(max_error_m) {
                    Some("geometric_limit")
                } else if metrics.delta > f64::from(max_error_m) {
                    Some("bounds_limit")
                } else if metrics.silhouette > f64::from(max_silhouette) {
                    Some("silhouette_limit")
                } else {
                    None
                }
            } else {
                Some("raster_limit")
            };
            if let Some(why) = failure {
                reason = why;
                rejected = if why == "raster_limit" {
                    json!({"triangles":target+remaining, "samples":0})
                } else {
                    json!({"triangles":target+remaining,"samples":metrics.forward.0+metrics.reverse.0,
                        "geometric_error_m":metrics.forward.1.max(metrics.reverse.1),
                        "aabb_delta_m":metrics.delta,"silhouette_error":metrics.silhouette})
                };
                metrics = Metrics::default();
                result = mesh.clone();
                after = before;
            }
        }
    }
    let actual = result
        .primitives
        .iter()
        .map(|p| corners(p) / 3)
        .sum::<usize>();
    let measured = actual < n;
    let report = json!({
        "source_triangles":n,"target_triangles":target,"actual_triangles":actual,
        "target_ratio":ratio,"actual_ratio":actual as f64/n as f64,"stop_reason":reason,
        "estimate":measured,"method":if measured {"vertices_and_centroids"} else {"identical"},
        "samples":metrics.forward.0+metrics.reverse.0,"forward_samples":metrics.forward.0,"reverse_samples":metrics.reverse.0,
        "forward_error_m":metrics.forward.1,"reverse_error_m":metrics.reverse.1,
        "max_error_m":metrics.forward.1.max(metrics.reverse.1),
        "silhouette_error":metrics.silhouette,"resolution":if measured {RES} else {0},
        "views":if measured {4} else {0},
        "aabb_before":before,"aabb_after":after,"aabb_delta_m":metrics.delta,
        "limits":{"max_error_m":max_error_m,"max_silhouette":max_silhouette,
            "triangles":MAX_TRIS,"vertices":MAX_TRIS*3,"passes":MAX_PASSES,
            "pixel_tests":MAX_PIXEL_TESTS,"degree":MAX_DEGREE},
        "locked_edges":locked.len(),"rejected_candidate":rejected,
    });
    Ok((result, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(material: usize) -> Primitive {
        let uv = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0.5, 0.5]];
        Primitive {
            positions: vec![
                [-1., -1., 0.],
                [1., -1., 0.],
                [1., 1., 0.],
                [-1., 1., 0.],
                [0., 0., 0.],
            ],
            normals: vec![[0., 0., 1.]; 5],
            uvs: uv.clone(),
            extra_uvs: vec![uv.iter().map(|[u, v]| [*v, *u]).collect()],
            tangents: vec![[1., 0., 0., 1.]; 5],
            indices: vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4],
            material: Some(material),
            ..Default::default()
        }
    }

    fn cube() -> Mesh {
        let mut primitives = vec![];
        for i in 0..6 {
            let mut p = face(i);
            let n = [DVec3::X, DVec3::Y, DVec3::Z][i % 3] * if i < 3 { 1. } else { -1. };
            let u = [DVec3::Y, DVec3::Z, DVec3::X][i % 3];
            for j in 0..p.positions.len() {
                let [x, y, _] = p.positions[j].map(f64::from);
                p.positions[j] = (n + x * u + y * n.cross(u)).as_vec3().to_array();
                p.tangents[j] = u.extend(1.).as_vec4().to_array();
                p.normals[j] = n.as_vec3().to_array();
            }
            primitives.push(p);
        }
        Mesh {
            id: "cube".into(),
            primitives,
        }
    }

    #[test]
    fn t13_solid_material_boundaries_and_uv_sets() -> Result<()> {
        let base = cube();
        let (half, report) = simplify(&base, 0.5, 0., 0., &[])?;
        assert_eq!(report["source_triangles"], 24);
        assert_eq!(report["actual_triangles"], 12);
        assert_eq!(report["target_triangles"], 12);
        assert_eq!(report["stop_reason"], "target_reached");
        assert_eq!(report["estimate"], true);
        assert_eq!(report["resolution"], RES);
        assert_eq!(report["samples"], 144);
        assert_eq!(report["max_error_m"], 0.);
        assert_eq!(report["silhouette_error"], 0.);
        assert_eq!(report["aabb_before"], report["aabb_after"]);
        for (p, original) in half.primitives.iter().zip(&base.primitives) {
            assert_eq!(p.material, original.material);
            assert_eq!(p.positions, original.positions[..4]);
            assert_eq!(p.normals, original.normals[..4]);
            assert_eq!(p.tangents, original.tangents[..4]);
            assert_eq!(p.uvs, original.uvs[..4]);
            assert_eq!(p.extra_uvs[0], original.extra_uvs[0][..4]);
            assert_eq!(p.indices.len(), 6);
            let edges: BTreeSet<_> = triangles(p)
                .flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)])
                .collect();
            for e in [(0, 1), (1, 2), (2, 3), (3, 0)] {
                assert!(edges.contains(&e));
            }
        }
        assert_eq!(simplify(&base, 0.5, 0., 0., &[])?, (half, report));
        Ok(())
    }

    #[test]
    fn t13_locked_edge_stops_before_requested_quarter() -> Result<()> {
        let base = cube();
        let (reduced, report) = simplify(&base, 0.25, 1., 1., &[(0, 4, 1)])?;
        assert_eq!(reduced.primitives[0], base.primitives[0]);
        assert_eq!(report["actual_triangles"], 14);
        assert_eq!(report["target_triangles"], 6);
        assert_eq!(report["stop_reason"], "protected_topology");
        for invalid in [(8, 1, 4), (2, 0, 2), (3, 1, 1), (1, 3, u32::MAX)] {
            assert!(simplify(&base, 0.5, 1., 1., &[invalid]).is_err());
        }
        Ok(())
    }

    #[test]
    fn t13_geometry_and_silhouette_have_independent_limits() -> Result<()> {
        let mut raised = Mesh {
            id: "raised".into(),
            primitives: vec![face(0)],
        };
        raised.primitives[0].positions[4][2] = 0.1;
        let (copy, report) = simplify(&raised, 0.5, 0.01, 1., &[])?;
        assert_eq!(copy, raised);
        assert_eq!(report["stop_reason"], "geometric_limit");
        let (copy, report) = simplify(&raised, 0.5, 0.3, 0.01, &[])?;
        assert_eq!(copy, raised);
        assert_eq!(report["stop_reason"], "silhouette_limit");
        assert_eq!(report["rejected_candidate"]["silhouette_error"], 1.);
        let (_, report) = simplify(&raised, 0.5, 0.3, 1., &[])?;
        assert_eq!(report["actual_triangles"], 2);
        assert_eq!(report["forward_samples"], 16);
        assert_eq!(report["reverse_samples"], 8);
        assert!((report["forward_error_m"].as_f64().unwrap() - 0.1).abs() < 1e-6);
        assert!(report["reverse_error_m"].as_f64().unwrap() > 0.);
        assert!((report["aabb_delta_m"].as_f64().unwrap() - 0.1).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn t13_unsupported_and_large_inputs_keep_original() -> Result<()> {
        let mut base = cube();
        let (copy, report) = simplify(&base, 1., 0., 0., &[])?;
        assert_eq!(copy, base);
        assert_eq!(report["method"], "identical");
        base.primitives[0].morphs.push(Default::default());
        let (copy, report) = simplify(&base, 0.5, 1., 1., &[])?;
        assert_eq!(copy, base);
        assert_eq!(report["stop_reason"], "deformable");
        base.primitives[0].morphs.clear();
        base.primitives[0].indices = [0, 1, 2].repeat(MAX_TRIS + 1);
        let (copy, report) = simplify(&base, 0.5, 1., 1., &[])?;
        assert_eq!(copy, base);
        assert_eq!(report["stop_reason"], "work_limit");
        assert_eq!(report["samples"], 0);
        assert!(simplify(&base, f32::NAN, 1., 1., &[]).is_err());
        assert!(simplify(&base, 0.5, 1., -1., &[]).is_err());
        base.primitives[1].indices[0] = 10;
        assert!(simplify(&base, 0.5, 1., 1., &[]).is_err());
        Ok(())
    }
}
