use crate::{Face, Mesh};
use anyhow::{Context, Result, ensure};
use glam::{DVec2, DVec3};

pub(crate) const MAX_CORNERS: usize = 4096;

pub(crate) fn points(
    mesh: &Mesh,
    indices: impl ExactSizeIterator<Item = usize>,
) -> Result<Vec<DVec3>> {
    ensure!(indices.len() >= 3, "E_DEGENERATE: fewer than three corners");
    ensure!(
        indices.len() <= MAX_CORNERS,
        "E_LIMIT: polygon exceeds {MAX_CORNERS} corners"
    );
    indices.map(|i| mesh.point(i)).collect()
}

fn pairs<T>(points: &[T]) -> impl Iterator<Item = (&T, &T)> {
    points.iter().zip(points.iter().cycle().skip(1))
}

fn area_vector(points: &[DVec3]) -> DVec3 {
    pairs(points)
        .map(|(&a, &b)| (a - points[0]).cross(b - points[0]))
        .sum()
}

pub(crate) fn normal(points: &[DVec3]) -> Result<DVec3> {
    let vector = area_vector(points);
    // A crossed profile can have zero signed area. Project it onto its actual
    // plane to report the crossing before falling back to a degeneracy error.
    let axis = vector
        .try_normalize()
        .or_else(|| {
            pairs(points).find_map(|(&a, &b)| (a - points[0]).cross(b - points[0]).try_normalize())
        })
        .context("E_DEGENERATE: collinear face")?;
    let span = points
        .iter()
        .map(|&p| (p - points[0]).length())
        .fold(0., f64::max);
    ensure!(
        points
            .iter()
            .all(|&p| (p - points[0]).dot(axis).abs() <= span * 1e-5),
        "E_NON_PLANAR: face exceeds plane tolerance"
    );
    Ok(axis)
}

fn turn(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}

fn simple(points: &[DVec2]) -> Result<()> {
    let n = points.len();
    for (i, (&a, &b)) in pairs(points).enumerate() {
        ensure!(a != b, "E_DEGENERATE: zero-length edge {i}");
        let c = points[(i + 2) % n];
        ensure!(
            turn(a, b, c) != 0. || (b - a).dot(c - b) > 0.,
            "E_SELF_INTERSECTION: backtracking edge {i}"
        );
        for j in i + 2..n {
            if i == 0 && j + 1 == n {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % n]);
            if a.max(b).cmplt(c.min(d)).any() || c.max(d).cmplt(a.min(b)).any() {
                continue;
            }
            let separated = |x: f64, y: f64| (x > 0. && y > 0.) || (x < 0. && y < 0.);
            ensure!(
                separated(turn(a, b, c), turn(a, b, d)) || separated(turn(c, d, a), turn(c, d, b)),
                "E_SELF_INTERSECTION: edges {i}, {j}"
            );
        }
    }
    Ok(())
}

/// Project onto the dominant plane and clip ears of a single simple ring.
/// Every result indexes the *face's corners*, preserving seams and winding.
pub fn triangulate(face: &Face, mesh: &Mesh) -> Result<Vec<[usize; 3]>> {
    let world = points(mesh, face.corners.iter().map(|c| c.vertex))?;
    let axis = normal(&world)?.abs();
    if world.len() == 3 {
        return Ok(vec![[0, 1, 2]]);
    }
    let p: Vec<_> = world
        .iter()
        .map(|v| {
            if axis.x >= axis.y && axis.x >= axis.z {
                DVec2::new(v.y, v.z)
            } else if axis.y >= axis.z {
                DVec2::new(v.z, v.x)
            } else {
                DVec2::new(v.x, v.y)
            }
        })
        .collect();
    simple(&p)?;
    let area = pairs(&p).map(|(&a, &b)| turn(p[0], a, b)).sum::<f64>();
    ensure!(area != 0., "E_DEGENERATE: zero area");
    let sign = area.signum();
    let mut ring: Vec<_> = (0..p.len()).collect();
    let mut triangles = Vec::with_capacity(p.len() - 2);
    while ring.len() > 3 {
        let n = ring.len();
        let ear = (0..n)
            .find_map(|i| {
                let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                if sign * turn(p[a], p[b], p[c]) <= 0. {
                    return None;
                }
                let occupied = ring.iter().any(|&j| {
                    j != a
                        && j != b
                        && j != c
                        && sign * turn(p[a], p[b], p[j]) >= 0.
                        && sign * turn(p[b], p[c], p[j]) >= 0.
                        && sign * turn(p[c], p[a], p[j]) >= 0.
                });
                (!occupied).then_some((i, [a, b, c]))
            })
            .context("E_TRIANGULATION: no nondegenerate ear")?;
        triangles.push(ear.1);
        ring.remove(ear.0);
    }
    ensure!(
        sign * turn(p[ring[0]], p[ring[1]], p[ring[2]]) > 0.,
        "E_DEGENERATE: final triangle"
    );
    triangles.push([ring[0], ring[1], ring[2]]);
    Ok(triangles)
}
