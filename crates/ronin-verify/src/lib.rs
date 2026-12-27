//! Reference CPU evaluation of glTF positions in world space, in metres.
//! Only LINEAR tracks and a single JOINTS_0/WEIGHTS_0 set are evaluated.
//! Unsupported data fails explicitly rather than being silently discarded.
use anyhow::{Context, Result, bail, ensure};
use glam::{Mat4, Quat, Vec3, Vec4};
use ronin_gltf::{Accessor, accessor, validate};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Pose {
    /// Global origin of each node, in the source index order.
    pub pivots: Vec<[f32; 3]>,
    /// World vertices per node, concatenated in primitive order, before indexing.
    pub vertices: Vec<Vec<[f32; 3]>>,
}

fn index(v: &Value) -> Result<usize> {
    Ok(usize::try_from(
        v.as_u64().context("E_REFERENCE: expected index")?,
    )?)
}

fn list(v: &Value) -> Result<&[Value]> {
    if v.is_null() {
        return Ok(&[]);
    }
    v.as_array()
        .map(Vec::as_slice)
        .context("E_FORMAT: expected array")
}

fn finite(v: &Value) -> Result<f32> {
    let value = v.as_f64().context("E_FORMAT: expected number")? as f32;
    ensure!(value.is_finite(), "E_NONFINITE: not representable as f32");
    Ok(value)
}

fn values<const N: usize>(value: &Value, default: [f32; N]) -> Result<[f32; N]> {
    if value.is_null() {
        return Ok(default);
    }
    let items = list(value)?;
    ensure!(items.len() == N, "E_TRANSFORM: unexpected vector length");
    let mut out = [0.; N];
    for (dst, x) in out.iter_mut().zip(items) {
        *dst = finite(x)?;
    }
    Ok(out)
}

fn decode<const N: usize>(row: &[u8]) -> Result<[f32; N]> {
    let (words, rest) = row.as_chunks::<4>();
    ensure!(
        words.len() == N && rest.is_empty(),
        "E_ACCESSOR: unexpected float row"
    );
    let mut out = [0.; N];
    for (dst, word) in out.iter_mut().zip(words) {
        *dst = f32::from_le_bytes(*word);
    }
    Ok(out)
}

fn floats<'a>(doc: &Value, bin: &'a [u8], id: &Value, n: usize) -> Result<Accessor<'a>> {
    let a = accessor(doc, bin, index(id)?)?;
    ensure!(
        a.components == n && a.component_type == 5126,
        "E_ACCESSOR_UNSUPPORTED: expected {n} floats"
    );
    Ok(a)
}

fn track(doc: &Value, bin: &[u8], sampler: &Value) -> Result<Vec<f32>> {
    ensure!(
        sampler.get("interpolation").is_none_or(|v| v == "LINEAR"),
        "E_INTERPOLATION_UNSUPPORTED: expected LINEAR"
    );
    let input = floats(doc, bin, &sampler["input"], 1)?;
    ensure!(input.count <= 1_000_000, "E_LIMIT: key count");
    let mut keys = Vec::with_capacity(input.count);
    for row in input.rows() {
        let [t] = decode(row)?;
        ensure!(
            t >= 0. && keys.last().is_none_or(|&prev| prev < t),
            "E_ANIMATION: keys must be nonnegative and strictly increasing"
        );
        keys.push(t);
    }
    ensure!(!keys.is_empty(), "E_ANIMATION: empty track");
    Ok(keys)
}

fn animation(doc: &Value, clip: usize) -> Result<&Value> {
    let a = doc["animations"]
        .get(clip)
        .context("E_REFERENCE: missing clip")?;
    ensure!(
        !list(&a["channels"])?.is_empty(),
        "E_ANIMATION: no channels"
    );
    Ok(a)
}

/// Union of key times and each sampler's interval midpoints, in seconds.
pub fn sample_times(doc: &Value, bin: &[u8], clip: usize) -> Result<Vec<f32>> {
    validate(doc, bin)?;
    let a = animation(doc, clip)?;
    let mut seen = BTreeSet::new();
    let mut times = Vec::new();
    for s in list(&a["samplers"])? {
        if seen.insert(index(&s["input"])?) {
            let keys = track(doc, bin, s)?;
            ensure!(
                times.len() + 2 * keys.len() <= 2_000_000,
                "E_LIMIT: sampling times"
            );
            times.extend(keys.windows(2).map(|pair| pair[0].midpoint(pair[1])));
            times.extend(keys);
        }
    }
    times.sort_unstable_by(f32::total_cmp);
    times.dedup();
    Ok(times)
}

fn rotation(x: [f32; 4]) -> Result<Quat> {
    let q = Quat::from_array(x);
    ensure!(
        (q.length_squared() - 1.).abs() <= 1e-4,
        "E_ROTATION: expected unit quaternion"
    );
    Ok(q.normalize())
}

fn matrix(x: [f32; 16]) -> Result<Mat4> {
    ensure!(
        [x[3], x[7], x[11], x[15]] == [0., 0., 0., 1.],
        "E_TRANSFORM: expected affine matrix"
    );
    Ok(Mat4::from_cols_array(&x))
}

struct Local {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    matrix: Option<Mat4>,
    weights: Option<Vec<f32>>,
}

impl Local {
    fn read(node: &Value) -> Result<Self> {
        Ok(Self {
            translation: Vec3::from_array(values(&node["translation"], [0.; 3])?),
            rotation: rotation(values(&node["rotation"], [0., 0., 0., 1.])?)?,
            scale: Vec3::from_array(values(&node["scale"], [1.; 3])?),
            matrix: node
                .get("matrix")
                .map(|m| matrix(values(m, [0.; 16])?))
                .transpose()?,
            weights: node
                .get("weights")
                .map(|w| list(w)?.iter().map(finite).collect::<Result<_>>())
                .transpose()?,
        })
    }

    fn transform(&self) -> Mat4 {
        self.matrix.unwrap_or_else(|| {
            Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
        })
    }
}

fn endpoints<const N: usize>(
    output: &Accessor<'_>,
    lo: usize,
    hi: usize,
) -> Result<([f32; N], [f32; N])> {
    let read = |i| {
        decode::<N>(
            output
                .rows()
                .nth(i)
                .context("E_ANIMATION: missing output")?,
        )
    };
    Ok((read(lo)?, read(hi)?))
}

fn animate(doc: &Value, bin: &[u8], clip: usize, time: f32, locals: &mut [Local]) -> Result<()> {
    let a = animation(doc, clip)?;
    for channel in list(&a["channels"])? {
        let sampler = &a["samplers"][index(&channel["sampler"])?];
        let keys = track(doc, bin, sampler)?;
        let hi = keys.partition_point(|&t| t < time).min(keys.len() - 1);
        let lo = hi.saturating_sub(1);
        let u = if lo == hi {
            0.
        } else {
            ((time - keys[lo]) / (keys[hi] - keys[lo])).clamp(0., 1.)
        };
        let target = &channel["target"];
        let local = locals
            .get_mut(index(&target["node"])?)
            .context("E_REFERENCE: target")?;
        let id = &sampler["output"];
        match target["path"].as_str() {
            Some(path @ ("translation" | "scale")) => {
                let (a, b) = endpoints::<3>(&floats(doc, bin, id, 3)?, lo, hi)?;
                let v = Vec3::from_array(a).lerp(Vec3::from_array(b), u);
                if path == "translation" {
                    local.translation = v
                } else {
                    local.scale = v
                }
            }
            Some("rotation") => {
                let (a, b) = endpoints::<4>(&floats(doc, bin, id, 4)?, lo, hi)?;
                local.rotation = rotation(a)?.slerp(rotation(b)?, u).normalize();
            }
            Some("weights") => {
                let output = floats(doc, bin, id, 1)?;
                let n = output.count / keys.len();
                let mut weights = Vec::with_capacity(n);
                for i in 0..n {
                    let ([a], [b]) = endpoints::<1>(&output, lo * n + i, hi * n + i)?;
                    weights.push(a * (1. - u) + b * u);
                }
                local.weights = Some(weights);
            }
            _ => bail!("E_ANIMATION: unsupported target"),
        }
    }
    Ok(())
}

// The document validator has already rejected cycles and duplicate parents.
// Traverse from all roots, including the trees outside the default scene.
fn globals(nodes: &[Value], locals: &[Local]) -> Result<Vec<Mat4>> {
    let mut root = vec![true; nodes.len()];
    for n in nodes {
        for child in list(&n["children"])? {
            root[index(child)?] = false;
        }
    }
    let mut world = vec![Mat4::IDENTITY; nodes.len()];
    let mut pending: Vec<_> = root
        .iter()
        .enumerate()
        .filter_map(|(i, &r)| r.then_some((i, Mat4::IDENTITY)))
        .collect();
    while let Some((i, parent)) = pending.pop() {
        world[i] = parent * locals[i].transform();
        ensure!(
            world[i].is_finite(),
            "E_NONFINITE: /nodes/{i} global matrix"
        );
        for child in list(&nodes[i]["children"])? {
            pending.push((index(child)?, world[i]));
        }
    }
    Ok(world)
}

// Skin positions are already in world space after applying the joint
// transforms and inverse binds. Applying the mesh node again would double it.
fn palette(doc: &Value, bin: &[u8], skin: &Value, world: &[Mat4]) -> Result<Vec<Mat4>> {
    let joints = list(&skin["joints"])?;
    let inverse = skin
        .get("inverseBindMatrices")
        .map(|id| floats(doc, bin, id, 16))
        .transpose()?;
    let mut matrices = Vec::with_capacity(joints.len());
    for (i, joint) in joints.iter().enumerate() {
        let bind = match &inverse {
            Some(a) => matrix(decode(a.rows().nth(i).context("E_SKIN: inverse binds")?)?)?,
            None => Mat4::IDENTITY,
        };
        let m = world[index(joint)?] * bind;
        ensure!(m.is_finite(), "E_NONFINITE: joint transform");
        matrices.push(m);
    }
    Ok(matrices)
}

fn deform(
    doc: &Value,
    bin: &[u8],
    attrs: &Value,
    palette: &[Mat4],
    points: &mut [Vec3],
) -> Result<()> {
    for name in attrs.as_object().context("E_MESH: attributes")?.keys() {
        if name.starts_with("JOINTS_") || name.starts_with("WEIGHTS_") {
            ensure!(
                name == "JOINTS_0" || name == "WEIGHTS_0",
                "E_SKIN_UNSUPPORTED: additional influence set"
            );
        }
    }
    let joints = accessor(doc, bin, index(&attrs["JOINTS_0"])?)?;
    let weights = floats(doc, bin, &attrs["WEIGHTS_0"], 4)?;
    ensure!(
        points.len() == joints.count && points.len() == weights.count,
        "E_SKIN: vertex association"
    );
    for ((point, indices), row) in points.iter_mut().zip(joints.rows()).zip(weights.rows()) {
        let ids: [usize; 4] = match joints.component_type {
            5121 => <[u8; 4]>::try_from(indices)?.map(usize::from),
            5123 => <[[u8; 2]; 4]>::try_from(indices.as_chunks::<2>().0)?
                .map(|v| usize::from(u16::from_le_bytes(v))),
            _ => bail!("E_SKIN: joint format"),
        };
        let w = Vec4::from_array(decode(row)?);
        ensure!(
            w.min_element() >= 0. && (w.element_sum() - 1.).abs() <= 1e-5,
            "E_SKIN: invalid weight sum"
        );
        let mut p = Vec3::ZERO;
        for (id, weight) in ids.into_iter().zip(w.to_array()) {
            let joint = palette
                .get(id)
                .context("E_SKIN: joint index outside palette")?;
            p += joint.transform_point3(*point) * weight;
        }
        *point = p;
    }
    Ok(())
}

fn morph(
    doc: &Value,
    bin: &[u8],
    targets: &[Value],
    weights: Option<&[f32]>,
    points: &mut [Vec3],
) -> Result<()> {
    let Some(weights) = weights else {
        return Ok(());
    };
    ensure!(weights.len() == targets.len(), "E_MORPH: weights count");
    for (target, &weight) in targets.iter().zip(weights) {
        ensure!(weight.is_finite(), "E_MORPH: nonfinite weight");
        if let Some(id) = target.get("POSITION") {
            let deltas = floats(doc, bin, id, 3)?;
            ensure!(points.len() == deltas.count, "E_MORPH: vertex association");
            for (point, row) in points.iter_mut().zip(deltas.rows()) {
                *point += Vec3::from_array(decode(row)?) * weight;
            }
        }
    }
    Ok(())
}

/// Evaluate node origins and all positions, applying morphs before skinning.
/// A missing clip selects the authored rest state. Times clamp at both ends.
pub fn pose(doc: &Value, bin: &[u8], clip: Option<usize>, time: f32) -> Result<Pose> {
    ensure!(time.is_finite(), "E_ANIMATION: nonfinite time");
    validate(doc, bin)?;
    let nodes = list(&doc["nodes"])?;
    let mut locals = nodes.iter().map(Local::read).collect::<Result<Vec<_>>>()?;
    if let Some(clip) = clip {
        animate(doc, bin, clip, time, &mut locals)?;
    }
    let world = globals(nodes, &locals)?;
    let pivots = world
        .iter()
        .map(|m| m.w_axis.truncate().to_array())
        .collect();
    let mut vertices = vec![Vec::new(); nodes.len()];
    let mut left = 15_000_000usize;
    for (i, node) in nodes.iter().enumerate() {
        let Some(id) = node.get("mesh") else { continue };
        let mesh = &doc["meshes"][index(id)?];
        let skin = node
            .get("skin")
            .map(|id| palette(doc, bin, &doc["skins"][index(id)?], &world))
            .transpose()?;
        let defaults = mesh
            .get("weights")
            .map(|w| list(w)?.iter().map(finite).collect::<Result<Vec<_>>>())
            .transpose()?;
        let weights = locals[i].weights.as_deref().or(defaults.as_deref());
        for primitive in list(&mesh["primitives"])? {
            let attrs = &primitive["attributes"];
            let positions = floats(doc, bin, &attrs["POSITION"], 3)?;
            left = left
                .checked_sub(positions.count)
                .context("E_LIMIT: expanded pose vertex count")?;
            let mut points = positions
                .rows()
                .map(|row| decode(row).map(Vec3::from_array))
                .collect::<Result<Vec<_>>>()?;
            morph(doc, bin, list(&primitive["targets"])?, weights, &mut points)?;
            if let Some(joints) = &skin {
                deform(doc, bin, attrs, joints, &mut points)?;
            } else {
                for point in &mut points {
                    *point = world[i].transform_point3(*point);
                }
            }
            ensure!(
                points.iter().all(|v| v.is_finite()),
                "E_NONFINITE: posed vertex at /nodes/{i}"
            );
            vertices[i].extend(points.into_iter().map(|v| v.to_array()));
        }
    }
    Ok(Pose { pivots, vertices })
}
