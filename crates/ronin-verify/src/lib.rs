//! Reference CPU evaluation of glTF positions in world space, in metres.
//! STEP, LINEAR and CUBICSPLINE tracks and all validated joint sets are evaluated.
//! Unsupported data fails explicitly rather than being silently discarded.
use anyhow::{Context, Result, bail, ensure};
use glam::{Mat4, Quat, Vec3, Vec4};
use ronin_gltf::{Accessor, accessor, validate};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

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

struct Segment {
    lo: usize,
    hi: usize,
    elapsed: f32,
    u: f32,
    cubic: bool,
}

impl Segment {
    fn at(keys: &[f32], sampler: &Value, time: f32) -> Self {
        // Inclusive search makes STEP jump exactly at the next key. Endpoints
        // are read directly, avoiding extrapolation and tangent evaluation.
        let lo = keys.partition_point(|&t| t <= time).saturating_sub(1);
        let hi = if time <= keys[lo] || sampler["interpolation"] == "STEP" {
            lo
        } else {
            (lo + 1).min(keys.len() - 1)
        };
        let elapsed = keys[hi] - keys[lo];
        let u = if hi == lo {
            0.
        } else {
            ((time - keys[lo]) / elapsed).clamp(0., 1.)
        };
        Self {
            lo,
            hi,
            elapsed,
            u,
            cubic: sampler["interpolation"] == "CUBICSPLINE",
        }
    }

    // Cubic blocks contain all in-tangents, then all values, then all
    // out-tangents. A morph frame holds one scalar per target in each block.
    fn sample<const N: usize>(
        &self,
        output: &Accessor<'_>,
        width: usize,
        slot: usize,
    ) -> Result<[f32; N]> {
        let stride = if self.cubic { 3 } else { 1 };
        let row =
            |key: usize, block: usize| output.values::<N>((stride * key + block) * width + slot);
        let v0 = row(self.lo, stride / 2)?;
        if self.lo == self.hi {
            return Ok(v0);
        }
        let v1 = row(self.hi, stride / 2)?;
        let u = self.u;
        let result = if self.cubic {
            let out0 = row(self.lo, 2)?;
            let in1 = row(self.hi, 0)?;
            let s = u * u * (3. - 2. * u);
            let a = self.elapsed * u * (1. - u) * (1. - u);
            let b = self.elapsed * u * u * (u - 1.);
            std::array::from_fn(|i| (1. - s) * v0[i] + s * v1[i] + a * out0[i] + b * in1[i])
        } else {
            std::array::from_fn(|i| (1. - u) * v0[i] + u * v1[i])
        };
        ensure!(
            result.iter().all(|x| x.is_finite()),
            "E_NONFINITE: animation sample"
        );
        Ok(result)
    }

    fn orientation(&self, output: &Accessor<'_>) -> Result<Quat> {
        if self.cubic || self.lo == self.hi {
            // Cubic quaternion splines interpolate components as stored,
            // without shortest-arc sign changes. Normalize after sampling.
            let q = Vec4::from_array(self.sample(output, 1, 0)?);
            let q = q
                .try_normalize()
                .context("E_ROTATION: singular cubic sample")?;
            return Ok(Quat::from_array(q.to_array()));
        }
        let read = |i| -> Result<Quat> { Ok(Quat::from_array(output.values(i)?).normalize()) };
        Ok(read(self.lo)?.slerp(read(self.hi)?, self.u).normalize())
    }
}

fn animate(doc: &Value, bin: &[u8], clip: usize, time: f32, locals: &mut [Local]) -> Result<()> {
    let a = animation(doc, clip)?;
    let mut tracks = BTreeMap::new();
    for channel in list(&a["channels"])? {
        let sampler = &a["samplers"][index(&channel["sampler"])?];
        let id = index(&sampler["input"])?;
        let keys = match tracks.entry(id) {
            std::collections::btree_map::Entry::Vacant(e) => e.insert(track(doc, bin, sampler)?),
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
        };
        let segment = Segment::at(keys, sampler, time);
        let target = &channel["target"];
        let local = locals
            .get_mut(index(&target["node"])?)
            .context("E_REFERENCE: target")?;
        let output = accessor(doc, bin, index(&sampler["output"])?)?;
        match target["path"].as_str() {
            Some("translation") => {
                local.translation = Vec3::from_array(segment.sample(&output, 1, 0)?)
            }
            Some("scale") => local.scale = Vec3::from_array(segment.sample(&output, 1, 0)?),
            Some("rotation") => local.rotation = segment.orientation(&output)?,
            Some("weights") => {
                let n = output.count / keys.len() / if segment.cubic { 3 } else { 1 };
                let weights = (0..n)
                    .map(|slot| segment.sample::<1>(&output, n, slot).map(|[w]| w))
                    .collect::<Result<Vec<_>>>()?;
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
    let count = attrs
        .as_object()
        .context("E_MESH: attributes")?
        .keys()
        .filter(|name| name.starts_with("JOINTS_"))
        .count();
    let mut sets = Vec::with_capacity(count);
    for i in 0..count {
        let joints = accessor(doc, bin, index(&attrs[format!("JOINTS_{i}")])?)?;
        let weights = accessor(doc, bin, index(&attrs[format!("WEIGHTS_{i}")])?)?;
        sets.push((joints, weights));
    }
    for (i, point) in points.iter_mut().enumerate() {
        let mut p = Vec3::ZERO;
        for (joints, weights) in &sets {
            for (id, weight) in joints
                .values::<4>(i)?
                .into_iter()
                .zip(weights.values::<4>(i)?)
            {
                let joint = palette
                    .get(id as usize)
                    .context("E_SKIN: joint index outside palette")?;
                p += joint.transform_point3(*point) * weight;
            }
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
