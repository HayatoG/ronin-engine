//! Rigid local colliders and a continuous, centered door clearance test.
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DVec2, DVec3};
use ronin_asset::{
    AssetBundle, Mesh,
    collision::{Collider, Shape},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Fit each referenced mesh once in its own coordinate system. Pose and scale
/// stay on the node. For deformable meshes this describes the base mesh only.
pub fn generate(bundle: &AssetBundle, kind: &str) -> Result<Vec<Collider>> {
    ensure!(
        matches!(kind, "box" | "sphere" | "capsule" | "convex"),
        "E_COLLIDER: unknown kind {kind}"
    );
    bundle.validate()?;
    let mut shapes = BTreeMap::new();
    let mut colliders = Vec::new();
    for (node, instance) in bundle.nodes.iter().enumerate() {
        let Some(mesh) = instance.mesh else { continue };
        let shape = match shapes.entry(mesh) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let collider = Collider {
                    node,
                    shape: fit(&bundle.meshes[mesh], kind)?,
                };
                collider.validate(bundle.nodes.len())?;
                entry.insert(collider.shape)
            }
        };
        colliders.push(Collider {
            node,
            shape: shape.clone(),
        });
    }
    Ok(colliders)
}

fn vec3(v: [f32; 3]) -> DVec3 {
    DVec3::from_array(v.map(f64::from))
}

// Round outward to contain the input, even when the center rounded off-axis.
fn outward(x: f64) -> f32 {
    let rounded = x as f32;
    if f64::from(rounded) < x {
        rounded.next_up()
    } else {
        rounded
    }
}

fn fit(mesh: &Mesh, kind: &str) -> Result<Shape> {
    let bounds = mesh.bounds()?;
    let (min, max) = (vec3(bounds.min), vec3(bounds.max));
    let center = ((min + max) * 0.5).as_vec3().to_array();
    let c = vec3(center);
    let half = (max - c).max(c - min);
    let points = mesh
        .primitives
        .iter()
        .flat_map(|p| p.positions.iter().copied().map(vec3));
    match kind {
        "box" => Ok(Shape::Box {
            center,
            // Preserve flat meshes like cloth as thin but valid boxes.
            half_extents: half.to_array().map(|x| outward(x.max(1e-6))),
        }),
        "sphere" | "capsule" => {
            let half_height = if kind == "sphere" {
                0.
            } else {
                (half.y - half.x.max(half.z)).max(0.) as f32
            };
            let h = f64::from(half_height);
            let radius = outward(
                points
                    .map(|p| {
                        let v = p - c;
                        (v - DVec3::Y * v.y.clamp(-h, h)).length_squared()
                    })
                    .fold(0., f64::max)
                    .sqrt(),
            );
            Ok(if kind == "sphere" {
                Shape::Sphere { center, radius }
            } else {
                Shape::Capsule {
                    center,
                    half_height,
                    radius,
                }
            })
        }
        "convex" => {
            ensure!(
                points.clone().take(1_000_001).count() <= 1_000_000,
                "E_LIMIT: convex input"
            );
            Ok(Shape::Convex {
                points: hull(points.collect())?.into(),
            })
        }
        _ => bail!("E_COLLIDER: unknown kind"),
    }
}

struct Face {
    vertices: [usize; 3],
    normal: DVec3,
}

impl Face {
    /// The original tetrahedron's centroid stays strictly inside every hull.
    fn new(points: &[DVec3], [a, b, c]: [usize; 3], inside: DVec3) -> Result<Self> {
        let normal = (points[b] - points[a])
            .cross(points[c] - points[a])
            .try_normalize()
            .context("E_COLLIDER: degenerate convex facet")?;
        Ok(if normal.dot(inside - points[a]) > 0. {
            Self {
                vertices: [a, c, b],
                normal: -normal,
            }
        } else {
            Self {
                vertices: [a, b, c],
                normal,
            }
        })
    }
}

/// Incremental convex hull. Furthest-first order keeps points on the interior
/// of a coplanar face from becoming vertices before that face's corners.
fn hull(mut points: Vec<DVec3>) -> Result<Vec<[f32; 3]>> {
    let order = |a: &DVec3, b: &DVec3| {
        a.x.total_cmp(&b.x)
            .then(a.y.total_cmp(&b.y))
            .then(a.z.total_cmp(&b.z))
    };
    points.sort_unstable_by(order);
    points.dedup();
    ensure!(points.len() >= 4, "E_COLLIDER: convex hull needs a volume");
    let farthest = |metric: &dyn Fn(DVec3) -> f64| {
        (0..points.len())
            .max_by(|&i, &j| metric(points[i]).total_cmp(&metric(points[j])))
            .unwrap_or(0)
    };
    let a = points[0];
    let b = farthest(&|p| p.distance_squared(a));
    let line = points[b] - a;
    let c = farthest(&|p| (p - a).cross(line).length_squared());
    let normal = line.cross(points[c] - a);
    let d = farthest(&|p| normal.dot(p - a).abs());
    let tolerance = line.length() * 1e-12;
    ensure!(
        normal.dot(points[d] - a).abs() > tolerance * normal.length(),
        "E_COLLIDER: coplanar convex input"
    );
    let inside = (a + points[b] + points[c] + points[d]) / 4.;
    let mut faces = [[0, b, c], [0, b, d], [0, c, d], [b, c, d]]
        .into_iter()
        .map(|v| Face::new(&points, v, inside))
        .collect::<Result<Vec<_>>>()?;
    let mut candidates = (1..points.len())
        .filter(|i| ![b, c, d].contains(i))
        .collect::<Vec<_>>();
    candidates.sort_unstable_by(|&i, &j| {
        points[j]
            .distance_squared(inside)
            .total_cmp(&points[i].distance_squared(inside))
            .then(i.cmp(&j))
    });
    let mut budget = 50_000_000usize;
    let mut horizon = BTreeSet::new();
    for i in candidates {
        budget = budget
            .checked_sub(faces.len())
            .context("E_LIMIT: convex facet tests")?;
        faces.retain(|face| {
            let [a, b, c] = face.vertices;
            if face.normal.dot(points[i] - points[a]) <= tolerance {
                return true;
            }
            // Interior edges of the visible patch are traversed twice.
            for (u, v) in [(a, b), (b, c), (c, a)] {
                if !horizon.remove(&(v, u)) {
                    horizon.insert((u, v));
                }
            }
            false
        });
        for (a, b) in std::mem::take(&mut horizon) {
            faces.push(Face::new(&points, [a, b, i], inside)?);
        }
    }
    let vertices = faces
        .into_iter()
        .flat_map(|face| face.vertices)
        .collect::<BTreeSet<_>>();
    Ok(vertices
        .into_iter()
        .map(|i| points[i].as_vec3().to_array())
        .collect())
}

fn polygon(mut p: Vec<DVec2>) -> Vec<DVec2> {
    p.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    if p.len() <= 2 {
        return p;
    }
    let mut boundary: Vec<DVec2> = vec![];
    for _ in 0..2 {
        let start = boundary.len();
        for &v in &p {
            while boundary.len() >= start + 2 {
                let b = boundary[boundary.len() - 1];
                let a = boundary[boundary.len() - 2];
                if (b - a).perp_dot(v - a) > 0. {
                    break;
                }
                boundary.pop();
            }
            boundary.push(v);
        }
        boundary.pop();
        p.reverse();
    }
    boundary
}

/// The Z sweep covers the complete depth of every collider. Project onto XY,
/// then subtract the vertical capsule core expanded only along X by margin.
/// The distance from the origin to that convex difference is compared to r.
fn distance(points: &[DVec2], radius: f64, height: f64, margin: f64) -> f64 {
    let mut difference = Vec::with_capacity(points.len() * 4);
    for &p in points {
        for x in [-margin, margin] {
            for y in [radius, height - radius] {
                difference.push(p - DVec2::new(x, y));
            }
        }
    }
    let boundary = polygon(difference);
    let mut inside = boundary.len() >= 3;
    let mut distance = f64::INFINITY;
    for (&p, &q) in edges(&boundary) {
        inside &= p.perp_dot(q) >= 0.;
        let d = q - p;
        let t = if p == q {
            0.
        } else {
            (-p.dot(d) / d.length_squared()).clamp(0., 1.)
        };
        distance = distance.min((p + t * d).length());
    }
    if inside { 0. } else { distance }
}

fn edges(p: &[DVec2]) -> impl Iterator<Item = (&DVec2, &DVec2)> {
    p.iter().zip(p.iter().cycle().skip(1))
}

/// Extrema of the other coordinate after clipping to an axis-aligned slab.
fn span(poly: &[DVec2], axis: usize, low: f64, high: f64) -> Option<[f64; 2]> {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut add = |v: DVec2| {
        min = min.min(v[1 - axis]);
        max = max.max(v[1 - axis]);
    };
    for (&p, &q) in edges(poly) {
        if (low..=high).contains(&p[axis]) {
            add(p);
        }
        for plane in [low, high] {
            if (p[axis] < plane && plane < q[axis]) || (q[axis] < plane && plane < p[axis]) {
                add(p.lerp(q, (plane - p[axis]) / (q[axis] - p[axis])));
            }
        }
    }
    (min <= max).then_some([min, max])
}

#[derive(Default)]
struct Projection {
    points: Vec<DVec2>,
    depth: f64,
    max_error: f64,
}

impl Projection {
    fn add(&mut self, v: DVec3) {
        self.points.push(v.truncate());
        self.depth = self.depth.max(v.z.abs());
    }

    fn new(shape: &Shape, matrix: DMat4) -> Self {
        let mut proj = Self::default();
        let transform = |v| matrix.transform_point3(v);
        match shape {
            Shape::Box {
                center,
                half_extents,
            } => {
                let h = vec3(*half_extents);
                for x in [-h.x, h.x] {
                    for y in [-h.y, h.y] {
                        for z in [-h.z, h.z] {
                            proj.add(transform(vec3(*center) + DVec3::new(x, y, z)));
                        }
                    }
                }
            }
            Shape::Convex { points } => {
                for p in points.iter() {
                    proj.add(transform(vec3(*p)));
                }
            }
            Shape::Sphere { center, radius } | Shape::Capsule { center, radius, .. } => {
                let h = if let Shape::Capsule { half_height, .. } = shape {
                    f64::from(*half_height)
                } else {
                    0.
                };
                // The XY projection is the ellipse L(unit disk), L Lᵀ = A Aᵀ
                // where A is the scaled XY part of the world transform.
                let axis = |i| matrix.row(i).truncate() * f64::from(*radius);
                let (u, v, w) = (axis(0), axis(1), axis(2));
                let a = u.length();
                let b = if a > 0. { u.dot(v) / a } else { 0. };
                let c = if a > 0. {
                    u.cross(v).length() / a
                } else {
                    v.length()
                };
                // A circumscribed polygon cannot open a false gap.
                const SIDES: usize = 256;
                let angle = std::f64::consts::PI / SIDES as f64;
                let scale = angle.cos().recip();
                proj.max_error = (scale - 1.) * (u.length_squared() + v.length_squared()).sqrt();
                for y in [-h, h] {
                    let cap = transform(vec3(*center) + y * DVec3::Y);
                    proj.depth = proj.depth.max(cap.z.abs() + w.length());
                    for i in 0..SIDES {
                        let (sin, cos) = (angle * (2 * i + 1) as f64).sin_cos();
                        proj.points
                            .push(cap.truncate() + scale * DVec2::new(a * cos, b * cos + c * sin));
                    }
                }
            }
        }
        proj.points = polygon(proj.points);
        proj
    }
}

/// Move a vertical capsule with its feet on Y=0 through X=0, along -Z.
/// Keep the scene fixed at the final key time of the "open" clip. Tangency
/// (including at the floor) is allowed within the reported tolerance.
pub fn corridor(bundle: &AssetBundle, radius: f32, height: f32, margin: f32) -> Result<Value> {
    ensure!(
        radius.is_finite()
            && radius > 0.
            && height.is_finite()
            && height >= 2. * radius
            && margin.is_finite()
            && margin >= 0.,
        "E_COLLIDER: invalid capsule or margin"
    );
    let generated;
    let colliders = if bundle.colliders.is_empty() {
        generated = generate(bundle, "box")?;
        &generated
    } else {
        bundle.validate()?;
        &bundle.colliders
    };
    ensure!(!colliders.is_empty(), "E_COLLIDER: empty corridor");
    let clip = bundle
        .clips
        .iter()
        .position(|c| c.id == "open")
        .context("E_ANIMATION: missing open clip")?;
    let time = bundle.clips[clip].duration();
    let world = bundle.world_matrices(&bundle.sample(clip, time)?)?;
    let (r, h, m) = (f64::from(radius), f64::from(height), f64::from(margin));
    let epsilon = 1e-6_f64.min(r * 1e-5);
    let mut covered = vec![false; bundle.nodes.len()];
    let mut blockers = BTreeSet::new();
    let (mut left, mut right, mut ceiling) = (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY);
    let (mut depth, mut max_error, mut min_clearance) = (0_f64, 0_f64, f64::INFINITY);
    for collider in colliders {
        collider.validate(bundle.nodes.len())?;
        let i = collider.node;
        covered[i] = true;
        let projection = Projection::new(
            &collider.shape,
            DMat4::from_cols_array(&world[i].map(f64::from)),
        );
        depth = depth.max(projection.depth);
        max_error = max_error.max(projection.max_error);
        let p = &projection.points;
        let clearance = distance(p, r, h, m) - r;
        min_clearance = min_clearance.min(clearance);
        if clearance < -epsilon {
            blockers.insert(&bundle.nodes[i].id);
        }
        if !p.iter().any(|v| v.y > 0.) {
            continue;
        }
        if let Some([min, max]) = span(p, 1, 0., h) {
            if max <= 0. {
                left = left.max(max);
            } else if min >= 0. {
                right = right.min(min);
            } else {
                left = 0.;
                right = 0.;
            }
        }
        if let Some([bottom, top]) = span(p, 0, 0., 0.)
            && top > 0.
        {
            ceiling = ceiling.min(bottom.max(0.));
        }
    }
    ensure!(
        bundle
            .nodes
            .iter()
            .enumerate()
            .all(|(i, n)| n.mesh.is_none() || covered[i]),
        "E_COLLIDER: missing node collider"
    );
    let width = right - left;
    let extent = depth + r + 0.01;
    Ok(json!({
        "passes":blockers.is_empty(),
        "blocking_nodes":blockers,
        "collider_count":colliders.len(),
        "clip":"open", "time_s":time,
        "path_m":[[0.,0.,extent],[0.,0.,-extent]],
        "clear_width_m":width.is_finite().then_some(width),
        "clear_height_m":ceiling.is_finite().then_some(ceiling),
        "capsule_radius_m":radius, "capsule_height_m":height, "margin_per_side_m":margin,
        "required_width_m":2.*(r+m), "min_clearance_m":min_clearance,
        "tolerance_m":epsilon, "projection_error_bound_m":max_error
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use ronin_asset::{Clip, Node, Primitive};
    use std::sync::Arc;

    fn cube() -> Mesh {
        let mut positions = vec![];
        for x in [-0.5, 0.5] {
            for y in [-0.5, 0.5] {
                for z in [-0.5, 0.5] {
                    positions.push([x, y, z]);
                }
            }
        }
        Mesh {
            id: "unit".into(),
            primitives: vec![Primitive {
                positions,
                indices: vec![
                    0, 1, 2, 2, 1, 3, 4, 6, 5, 6, 7, 5, 0, 4, 1, 4, 5, 1, 2, 3, 6, 3, 7, 6, 0, 2,
                    4, 4, 2, 6, 1, 5, 3, 5, 7, 3,
                ],
                ..Default::default()
            }],
        }
    }

    fn piece(id: &str, translation: [f32; 3], scale: [f32; 3]) -> Node {
        Node {
            id: id.into(),
            mesh: Some(0),
            translation,
            scale,
            ..Default::default()
        }
    }

    // Independent fixture. The door is a transformed child of the pivot.
    fn door(width: f32, angle: f32) -> AssetBundle {
        let pivot = Node {
            id: "pivot".into(),
            translation: [-width / 2., 0., 0.],
            ..Default::default()
        };
        let mut leaf = piece("leaf", [width / 2., 1.15, -0.02], [width, 2.28, 0.04]);
        leaf.parent = Some(0);
        AssetBundle {
            nodes: vec![
                pivot,
                leaf,
                piece("left", [-width / 2. - 0.1, 1.15, 0.], [0.2, 2.3, 0.3]),
                piece("right", [width / 2. + 0.1, 1.15, 0.], [0.2, 2.3, 0.3]),
                piece("lintel", [0., 2.4, 0.], [1.6, 0.2, 0.3]),
            ],
            meshes: vec![cube()],
            clips: vec![Clip::rotation(
                "open",
                0,
                vec![0., 1.5],
                vec![
                    Quat::IDENTITY.to_array(),
                    Quat::from_rotation_y(angle.to_radians()).to_array(),
                ],
            )],
            ..Default::default()
        }
    }

    #[test]
    fn fits_shared_local_shapes_and_removes_interior_points() -> Result<()> {
        let mut bundle = door(0.9, 90.);
        let p = &mut bundle.meshes[0].primitives[0];
        for position in &mut p.positions {
            position[1] *= 4.;
            position[0] += 2.;
        }
        p.positions
            .extend([[2., 0., 0.], [2., 2., 0.], [2.5, 2., 0.5]]);
        let original = bundle.clone();
        for kind in ["box", "sphere", "capsule", "convex"] {
            let colliders = generate(&bundle, kind)?;
            assert_eq!(colliders.len(), 4);
            let c = &colliders[0];
            assert_eq!(c.node, 1);
            assert_eq!(c.shape, colliders[1].shape);
            assert_eq!(*c, serde_json::from_value(serde_json::to_value(c)?)?);
            match &c.shape {
                Shape::Box {
                    center,
                    half_extents,
                } => {
                    assert_eq!(*center, [2., 0., 0.]);
                    assert_eq!(*half_extents, [0.5, 2., 0.5]);
                }
                Shape::Sphere { center, radius } => {
                    assert_eq!(*center, [2., 0., 0.]);
                    assert!((radius - 4.5_f32.sqrt()).abs() < 1e-6);
                }
                Shape::Capsule {
                    center,
                    radius,
                    half_height,
                } => {
                    assert_eq!(*center, [2., 0., 0.]);
                    assert_eq!(*half_height, 1.5);
                    assert!((radius - 0.75_f32.sqrt()).abs() < 1e-6);
                }
                Shape::Convex { points } => {
                    assert_eq!(points.len(), 8);
                    let Shape::Convex { points: other } = &colliders[1].shape else {
                        unreachable!()
                    };
                    assert!(Arc::ptr_eq(points, other));
                }
            }
        }
        assert_eq!(bundle, original);
        assert!(generate(&bundle, "bad").is_err());
        for p in &mut bundle.meshes[0].primitives[0].positions {
            p[2] = 0.;
        }
        assert!(generate(&bundle, "convex").is_err());
        assert!(generate(&bundle, "box").is_ok());
        Ok(())
    }

    #[test]
    fn t14_open_sweep_measures_the_real_gap_including_margin() -> Result<()> {
        for (width, passes) in [(0.9, true), (0.65, false), (0.74, true), (0.73, false)] {
            let mut b = door(width, 90.);
            for kind in ["box", "convex"] {
                b.colliders = generate(&b, kind)?;
                let report = corridor(&b, 0.35, 1.8, 0.02)?;
                assert_eq!(report["passes"], passes, "{report}");
                assert_eq!(report["collider_count"], 4);
                assert_eq!(report["time_s"], 1.5);
                for (k, expected) in [
                    ("clear_width_m", f64::from(width)),
                    ("required_width_m", 0.74),
                    ("clear_height_m", 2.3),
                ] {
                    assert!(
                        (report[k].as_f64().unwrap() - expected).abs() < 1e-6,
                        "{k} {report}"
                    );
                }
            }
        }
        assert_eq!(corridor(&door(0.73, 90.), 0.35, 1.8, 0.)?["passes"], true);
        Ok(())
    }

    #[test]
    fn partial_rotation_lowered_lintel_and_attached_details_block() -> Result<()> {
        let measure = |b: &AssetBundle| corridor(b, 0.35, 1.8, 0.02);
        let mut b = door(0.9, 60.);
        assert_eq!(measure(&b)?["blocking_nodes"], json!(["leaf"]));
        b = door(0.9, 90.);
        b.nodes[4].translation[1] = 1.8;
        assert_eq!(measure(&b)?["blocking_nodes"], json!(["lintel"]));
        b.nodes[4].translation[1] = 2.4;
        let mut knob = piece("knob", [0.8, 1., 0.1], [0.05; 3]);
        knob.parent = Some(0);
        b.nodes.push(knob);
        assert_eq!(measure(&b)?["blocking_nodes"], json!(["knob"]));
        b.nodes.pop();
        b.colliders = generate(&b, "box")?;
        for shape in [
            Shape::Sphere {
                center: [0.; 3],
                radius: 1.1,
            },
            Shape::Capsule {
                center: [0.; 3],
                radius: 1.1,
                half_height: 0.1,
            },
        ] {
            b.colliders[1].shape = shape;
            let r = measure(&b)?;
            assert_eq!(r["blocking_nodes"], json!(["left"]));
            assert!(r["projection_error_bound_m"].as_f64().unwrap() > 0.);
        }
        b.colliders.pop();
        assert!(measure(&b).is_err());
        Ok(())
    }

    #[test]
    fn rounded_cap_passes_under_corner_and_bad_inputs_fail() -> Result<()> {
        let mut b = door(0.9, 90.);
        b.nodes.push(piece("corner", [0.33, 1.77, 0.], [0.04; 3]));
        let report = corridor(&b, 0.35, 1.8, 0.02)?;
        assert_eq!(report["passes"], true, "{report}");
        b.nodes.last_mut().unwrap().translation[1] -= 0.25;
        assert_eq!(corridor(&b, 0.35, 1.8, 0.02)?["passes"], false);
        assert!(corridor(&b, 0., 1.8, 0.02).is_err());
        assert!(corridor(&b, 0.35, 0.6, 0.02).is_err());
        assert!(corridor(&b, 0.35, 1.8, -0.02).is_err());
        assert!(corridor(&b, 0.35, f32::NAN, 0.02).is_err());
        b.clips.clear();
        assert!(corridor(&b, 0.35, 1.8, 0.02).is_err());
        Ok(())
    }
}
