//! Validation for the local triangle profile, separate from opaque GLB parsing.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{collections::BTreeSet, io::Cursor};

fn array<'a>(parent: &'a Value, name: &str) -> Result<&'a [Value]> {
    match parent.get(name) {
        None => Ok(&[]),
        Some(v) => v
            .as_array()
            .map(Vec::as_slice)
            .with_context(|| format!("E_FORMAT: expected array {name}")),
    }
}

fn number(v: &Value) -> Result<usize> {
    usize::try_from(v.as_u64().context("E_RANGE: expected unsigned integer")?)
        .context("E_RANGE: integer overflow")
}

fn offset(v: &Value) -> Result<usize> {
    v.get("byteOffset")
        .map(number)
        .transpose()
        .map(Option::unwrap_or_default)
}

fn reference<'a>(values: &'a [Value], key: &Value, name: &str) -> Result<&'a Value> {
    values
        .get(number(key)?)
        .with_context(|| format!("E_REFERENCE: invalid {name} index"))
}

fn optional(doc: &Value, object: &Value, field: &str, table: &str) -> Result<()> {
    if let Some(index) = object.get(field) {
        reference(array(doc, table)?, index, table)?;
    }
    Ok(())
}

fn view<'a>(v: &Value, bin: &'a [u8]) -> Result<&'a [u8]> {
    ensure!(v["buffer"] == 0, "E_REFERENCE: expected embedded buffer 0");
    let offset = offset(v)?;
    let len = number(&v["byteLength"])?;
    ensure!(len > 0, "E_RANGE: empty bufferView");
    if let Some(stride) = v.get("byteStride") {
        let stride = number(stride)?;
        ensure!(
            (4..=252).contains(&stride) && stride.is_multiple_of(4),
            "E_RANGE: invalid byteStride"
        );
    }
    bin.get(offset..)
        .and_then(|b| b.get(..len))
        .context("E_RANGE: bufferView outside BIN")
}

/// A range-checked view into one accessor. Fields describe little-endian elements.
#[derive(Debug)]
pub struct Accessor<'a> {
    pub count: usize,
    pub component_type: u32,
    pub components: usize,
    pub normalized: bool,
    data: &'a [u8],
    stride: usize,
    width: usize,
    interleaved: bool,
}

impl<'a> Accessor<'a> {
    /// Decode one element for animation, morphs or skinning. Unnormalized
    /// u8/u16 joint indices are exactly representable as f32. Keep u32
    /// triangle indices on the integer path to avoid losing precision.
    pub fn values<const N: usize>(&self, index: usize) -> Result<[f32; N]> {
        ensure!(self.components == N, "E_ACCESSOR: unexpected element width");
        let row = self
            .rows()
            .nth(index)
            .context("E_ACCESSOR: missing element")?;
        let mut output = [0.; N];
        let component_bytes = self.width / self.components;
        for (dst, raw) in output.iter_mut().zip(row.chunks_exact(component_bytes)) {
            *dst = match (self.component_type, self.normalized) {
                (5126, false) => f32::from_le_bytes(raw.try_into()?),
                (5120, true) => (f32::from(raw[0] as i8) / 127.).max(-1.),
                (5121, true) => f32::from(raw[0]) / 255.,
                (5122, true) => (f32::from(i16::from_le_bytes(raw.try_into()?)) / 32767.).max(-1.),
                (5123, true) => f32::from(u16::from_le_bytes(raw.try_into()?)) / 65535.,
                (5121, false) => f32::from(raw[0]),
                (5123, false) => f32::from(u16::from_le_bytes(raw.try_into()?)),
                _ => bail!(
                    "E_ACCESSOR_UNSUPPORTED: expected float, normalized integer or joint data"
                ),
            };
            ensure!(dst.is_finite(), "E_NONFINITE: accessor element");
        }
        Ok(output)
    }

    /// One element per slice, excluding any neighboring interleaved attributes.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &'a [u8]> + '_ {
        self.data
            .chunks(self.stride)
            .map(|chunk| &chunk[..self.width])
    }
}

pub fn accessor<'a>(doc: &Value, bin: &'a [u8], index: usize) -> Result<Accessor<'a>> {
    let a = array(doc, "accessors")?
        .get(index)
        .context("E_REFERENCE: invalid accessor")?;
    ensure!(
        a.get("sparse").is_none(),
        "E_SPARSE_UNSUPPORTED: /accessors/{index}"
    );
    let v = reference(array(doc, "bufferViews")?, &a["bufferView"], "bufferView")?;
    let data = view(v, bin)?;
    let component_type = u32::try_from(number(&a["componentType"])?)?;
    let size: usize = match component_type {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => bail!("E_COMPONENT: /accessors/{index}"),
    };
    let components = match a["type"].as_str() {
        Some("SCALAR") => 1,
        Some("VEC2") => 2,
        Some("VEC3") => 3,
        Some("VEC4") => 4,
        Some("MAT4") if component_type == 5126 => 16,
        _ => bail!("E_ACCESSOR_UNSUPPORTED: /accessors/{index}/type"),
    };
    let normalized = match a.get("normalized") {
        Some(value) => value
            .as_bool()
            .context("E_FORMAT: normalized must be boolean")?,
        None => false,
    };
    ensure!(
        !normalized || component_type < 5125,
        "E_FORMAT: invalid normalization"
    );
    let start = offset(a)?;
    let count = number(&a["count"])?;
    let width = components * size;
    let stride = v
        .get("byteStride")
        .map(number)
        .transpose()?
        .unwrap_or(width);
    ensure!(
        start.is_multiple_of(size) && offset(v)?.is_multiple_of(size) && stride >= width,
        "E_RANGE: invalid alignment or stride"
    );
    let span = count
        .checked_sub(1)
        .and_then(|n| n.checked_mul(stride))
        .and_then(|n| n.checked_add(width))
        .context("E_RANGE: empty or overflowing accessor")?;
    let data = data
        .get(start..)
        .and_then(|b| b.get(..span))
        .context("E_RANGE: accessor outside bufferView")?;
    Ok(Accessor {
        count,
        component_type,
        components,
        normalized,
        data,
        stride,
        width,
        interleaved: v.get("byteStride").is_some(),
    })
}

fn images(doc: &Value, bin: &[u8]) -> Result<()> {
    let mut memory = 0u64;
    let mut encoded = 0usize;
    for img in array(doc, "images")? {
        ensure!(
            img.get("uri").is_none(),
            "E_EXTERNAL_UNSUPPORTED: image uri"
        );
        let v = reference(
            array(doc, "bufferViews")?,
            &img["bufferView"],
            "image bufferView",
        )?;
        ensure!(v.get("byteStride").is_none(), "E_RANGE: image byteStride");
        let bytes = view(v, bin)?;
        encoded = encoded
            .checked_add(bytes.len())
            .context("E_LIMIT: encoded images")?;
        ensure!(encoded <= crate::MAX_BYTES, "E_LIMIT: encoded images");
        let format = match img["mimeType"].as_str() {
            Some("image/png") => image::ImageFormat::Png,
            Some("image/jpeg") => image::ImageFormat::Jpeg,
            _ => bail!("E_IMAGE_UNSUPPORTED: expected embedded PNG or JPEG"),
        };
        let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .context("E_IMAGE: invalid header")?;
        ensure!(
            (1..=8192).contains(&w) && (1..=8192).contains(&h),
            "E_LIMIT: image dimensions"
        );
        // Conservative bound for RGBA16 PNG. JPEG decodes to at most RGBA8.
        let bytes_per_pixel = if format == image::ImageFormat::Png && bytes.get(24) == Some(&16) {
            8
        } else {
            4
        };
        memory += u64::from(w) * u64::from(h) * bytes_per_pixel;
        ensure!(memory <= 512 * 1024 * 1024, "E_LIMIT: decoded images");
    }
    for t in array(doc, "textures")? {
        reference(array(doc, "images")?, &t["source"], "texture source")?;
        optional(doc, t, "sampler", "samplers")?;
    }
    for m in array(doc, "materials")? {
        for p in [
            "/pbrMetallicRoughness/baseColorTexture",
            "/pbrMetallicRoughness/metallicRoughnessTexture",
            "/normalTexture",
            "/occlusionTexture",
            "/emissiveTexture",
        ] {
            if let Some(info) = m.pointer(p) {
                reference(array(doc, "textures")?, &info["index"], "texture")?;
            }
        }
    }
    Ok(())
}

fn hierarchy(doc: &Value) -> Result<()> {
    let nodes = array(doc, "nodes")?;
    ensure!(nodes.len() <= 100_000, "E_LIMIT: nodes");
    let mut parents = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        ensure!(node.is_object(), "E_FORMAT: node");
        optional(doc, node, "skin", "skins")?;
        optional(doc, node, "mesh", "meshes")?;
        optional(doc, node, "camera", "cameras")?;
        for (key, size) in [
            ("matrix", 16),
            ("translation", 3),
            ("rotation", 4),
            ("scale", 3),
        ] {
            if let Some(v) = node.get(key) {
                ensure!(
                    key == "matrix" || node.get("matrix").is_none(),
                    "E_TRANSFORM: mixed TRS and matrix"
                );
                let numbers = v.as_array().context("E_TRANSFORM: expected array")?;
                ensure!(
                    numbers.len() == size
                        && numbers
                            .iter()
                            .all(|x| x.as_f64().is_some_and(|n| (n as f32).is_finite())),
                    "E_TRANSFORM: /nodes/{i}/{key}"
                );
                if key == "rotation" {
                    let norm: f64 = numbers
                        .iter()
                        .filter_map(Value::as_f64)
                        .map(|n| n * n)
                        .sum();
                    ensure!((norm - 1.).abs() < 1e-4, "E_TRANSFORM: non-unit rotation");
                }
            }
        }
        for child in array(node, "children")? {
            let parent = parents
                .get_mut(number(child)?)
                .context("E_REFERENCE: child")?;
            ensure!(
                parent.replace(i).is_none(),
                "E_HIERARCHY: multiple parents or duplicate child"
            );
        }
    }
    // Visit also orphan nodes. A chain longer than the profile limit is invalid.
    let mut depths = vec![0usize; nodes.len()];
    for i in 0..nodes.len() {
        let mut path = Vec::new();
        let mut current = Some(i);
        let mut depth = 0;
        while let Some(n) = current {
            if depths[n] != 0 {
                ensure!(depths[n] != usize::MAX, "E_CYCLE: /nodes/{n}");
                depth = depths[n];
                break;
            }
            ensure!(path.len() < 256, "E_LIMIT: hierarchy depth");
            depths[n] = usize::MAX;
            path.push(n);
            current = parents[n];
        }
        for n in path.into_iter().rev() {
            depth += 1;
            ensure!(depth <= 256, "E_LIMIT: hierarchy depth");
            depths[n] = depth;
        }
    }
    optional(doc, doc, "scene", "scenes")?;
    for scene in array(doc, "scenes")? {
        let mut seen = BTreeSet::new();
        for root in array(scene, "nodes")? {
            let i = number(root)?;
            ensure!(
                parents.get(i) == Some(&None) && seen.insert(i),
                "E_HIERARCHY: invalid scene root"
            );
        }
    }
    Ok(())
}

fn get<'a, 'b>(items: &'a [Accessor<'b>], key: &Value) -> Result<&'a Accessor<'b>> {
    items
        .get(number(key)?)
        .context("E_REFERENCE: invalid accessor index")
}

fn check_weights(object: &Value, morphs: usize) -> Result<()> {
    if object.get("weights").is_some() {
        let weights = array(object, "weights")?;
        ensure!(
            morphs > 0
                && weights.len() == morphs
                && weights
                    .iter()
                    .all(|w| w.as_f64().is_some_and(|x| (x as f32).is_finite())),
            "E_MORPH: invalid default weights"
        );
    }
    Ok(())
}

// Validate every set, including influences after the first four. A mesh may be
// instantiated under several skins, so the smallest palette is authoritative.
fn influences(
    attrs: &Value,
    data: &[Accessor<'_>],
    count: usize,
    limit: Option<usize>,
    budget: &mut usize,
) -> Result<()> {
    let keys = attrs.as_object().context("E_MESH: expected attributes")?;
    let n = keys
        .keys()
        .filter(|name| name.starts_with("JOINTS_"))
        .count();
    ensure!(
        n == keys
            .keys()
            .filter(|name| name.starts_with("WEIGHTS_"))
            .count(),
        "E_SKIN: unmatched influence set"
    );
    if n == 0 {
        ensure!(limit.is_none(), "E_SKIN: skinned mesh without weights");
        return Ok(());
    }
    *budget = budget
        .checked_sub(n.saturating_mul(count))
        .context("E_LIMIT: skin influence reads")?;
    let mut sets = Vec::with_capacity(n);
    for set in 0..n {
        let lookup = |name: &str| {
            get(
                data,
                keys.get(&format!("{name}_{set}"))
                    .context("E_SKIN: non-consecutive influence attributes")?,
            )
        };
        sets.push((lookup("JOINTS")?, lookup("WEIGHTS")?));
    }
    let mut nonzero = BTreeSet::new();
    for i in 0..count {
        let mut sum = 0f64;
        nonzero.clear();
        for (joints, weights) in &sets {
            for (id, w) in joints
                .values::<4>(i)?
                .into_iter()
                .zip(weights.values::<4>(i)?)
            {
                let id = id as usize;
                ensure!(
                    limit.is_none_or(|size| id < size),
                    "E_SKIN: vertex {i} joint outside palette"
                );
                ensure!(
                    w >= 0. && (w == 0. || nonzero.insert(id)),
                    "E_SKIN: negative weight or repeated positive joint at vertex {i}"
                );
                sum += f64::from(w);
            }
        }
        ensure!(
            (sum - 1.).abs() <= 1e-5,
            "E_SKIN: weights at vertex {i} sum to {sum}"
        );
    }
    Ok(())
}

fn meshes(doc: &Value, data: &[Accessor<'_>]) -> Result<()> {
    let mut total = 0usize;
    let meshes = array(doc, "meshes")?;
    let mut limits: Vec<Option<usize>> = vec![None; meshes.len()];
    let mut skin_budget = 64_000_000usize;
    for node in array(doc, "nodes")? {
        if let Some(id) = node.get("skin") {
            let skin = reference(array(doc, "skins")?, id, "skin")?;
            let size = array(skin, "joints")?.len();
            let limit = limits
                .get_mut(number(&node["mesh"])?)
                .context("E_SKIN: missing mesh")?;
            *limit = Some(limit.unwrap_or(size).min(size));
        }
        if node.get("weights").is_some() {
            let mesh = reference(meshes, &node["mesh"], "morph mesh")?;
            let p = array(mesh, "primitives")?
                .first()
                .context("E_MESH: no primitives")?;
            check_weights(node, array(p, "targets")?.len())?;
        }
    }
    for (mesh, limit) in meshes.iter().zip(limits) {
        let primitives = array(mesh, "primitives")?;
        ensure!(!primitives.is_empty(), "E_MESH: empty primitives");
        let morphs = array(&primitives[0], "targets")?.len();
        check_weights(mesh, morphs)?;
        for p in primitives {
            ensure!(
                p.get("mode").is_none_or(|v| v == 4),
                "E_MODE_UNSUPPORTED: expected triangles"
            );
            optional(doc, p, "material", "materials")?;
            let pos = get(data, &p["attributes"]["POSITION"])?;
            ensure!(
                pos.components == 3 && pos.component_type == 5126,
                "E_MESH: POSITION format"
            );
            let targets = array(p, "targets")?;
            ensure!(targets.len() == morphs, "E_MORPH: inconsistent targets");
            for (set, attrs) in std::iter::once(&p["attributes"]).chain(targets).enumerate() {
                let attributes = attrs.as_object().context("E_FORMAT: attributes")?;
                ensure!(!attributes.is_empty(), "E_MORPH: empty target");
                for (name, id) in attributes {
                    let attr = get(data, id)?;
                    ensure!(attr.count == pos.count, "E_MESH: {name} count");
                    if name.starts_with("JOINTS_") {
                        ensure!(
                            attr.components == 4
                                && matches!(attr.component_type, 5121 | 5123)
                                && !attr.normalized,
                            "E_SKIN: joints format"
                        );
                    }
                    if name.starts_with("WEIGHTS_") {
                        ensure!(
                            attr.components == 4
                                && (attr.component_type == 5126
                                    || matches!(attr.component_type, 5121 | 5123)
                                        && attr.normalized),
                            "E_SKIN: weights format"
                        );
                    }
                    if set != 0 {
                        ensure!(
                            matches!(name.as_str(), "POSITION" | "NORMAL" | "TANGENT")
                                && p["attributes"].get(name).is_some()
                                && attr.components == 3
                                && attr.component_type == 5126,
                            "E_MORPH: unsupported or missing base attribute for {name}"
                        );
                    }
                }
            }
            influences(&p["attributes"], data, pos.count, limit, &mut skin_budget)?;
            let indices = p.get("indices").map(|v| get(data, v)).transpose()?;
            let count = indices.map_or(pos.count, |a| a.count);
            ensure!(count.is_multiple_of(3), "E_MESH: incomplete triangles");
            total = total
                .checked_add(count / 3)
                .context("E_LIMIT: triangle count")?;
            ensure!(total <= 5_000_000, "E_LIMIT: triangles");
            if let Some(a) = indices {
                ensure!(
                    a.components == 1 && !a.normalized && !a.interleaved,
                    "E_MESH: index format"
                );
                for row in a.rows() {
                    let id = match a.component_type {
                        5121 => u32::from(row[0]),
                        5123 => u32::from(u16::from_le_bytes(row.try_into()?)),
                        5125 => u32::from_le_bytes(row.try_into()?),
                        _ => bail!("E_MESH: indices must be unsigned"),
                    };
                    ensure!(
                        (id as usize) < pos.count,
                        "E_REFERENCE: vertex index outside POSITION"
                    );
                }
            }
        }
    }
    Ok(())
}

fn motion(doc: &Value, data: &[Accessor<'_>]) -> Result<()> {
    let nodes = array(doc, "nodes")?;
    for skin in array(doc, "skins")? {
        optional(doc, skin, "skeleton", "nodes")?;
        let joints = array(skin, "joints")?;
        ensure!(!joints.is_empty(), "E_SKIN: empty joints");
        let mut used = BTreeSet::new();
        for joint in joints {
            reference(nodes, joint, "joint")?;
            ensure!(used.insert(number(joint)?), "E_SKIN: duplicate joint");
        }
        if let Some(id) = skin.get("inverseBindMatrices") {
            let a = get(data, id)?;
            ensure!(
                a.components == 16 && a.count >= joints.len(),
                "E_SKIN: inverse bind matrices"
            );
            for i in 0..joints.len() {
                let m = a.values::<16>(i)?;
                ensure!(
                    [m[3], m[7], m[11], m[15]] == [0., 0., 0., 1.],
                    "E_SKIN: non-affine inverse bind matrix"
                );
            }
        }
    }
    let mut inspected = BTreeSet::new();
    let mut rotations = BTreeSet::new();
    for clip in array(doc, "animations")? {
        let samplers = array(clip, "samplers")?;
        for sampler in samplers {
            let times = get(data, &sampler["input"])?;
            get(data, &sampler["output"])?;
            ensure!(
                times.components == 1 && times.component_type == 5126,
                "E_ANIMATION: input format"
            );
            let input = number(&sampler["input"])?;
            if inspected.insert(input) {
                let mut prev = None;
                for i in 0..times.count {
                    let [time] = times.values(i)?;
                    ensure!(
                        time >= 0. && prev.is_none_or(|p| p < time),
                        "E_ANIMATION: invalid key time at /accessors/{input}/{i}"
                    );
                    prev = Some(time);
                }
                for (name, at) in [("min", 0), ("max", times.count - 1)] {
                    let bounds = array(&doc["accessors"][input], name)?;
                    let [time] = times.values(at)?;
                    ensure!(
                        bounds.len() == 1 && bounds[0].as_f64().is_some_and(|v| v as f32 == time),
                        "E_ANIMATION: incorrect /accessors/{input}/{name}"
                    );
                }
            }
            ensure!(
                sampler["interpolation"] != "CUBICSPLINE" || times.count >= 2,
                "E_ANIMATION: cubic needs at least two keys"
            );
            ensure!(
                sampler.get("interpolation").is_none_or(|mode| matches!(
                    mode.as_str(),
                    Some("LINEAR" | "STEP" | "CUBICSPLINE")
                )),
                "E_ANIMATION: interpolation"
            );
        }
        let mut targets = BTreeSet::new();
        ensure!(
            !array(clip, "channels")?.is_empty(),
            "E_ANIMATION: no channels"
        );
        for channel in array(clip, "channels")? {
            let sampler = reference(samplers, &channel["sampler"], "animation sampler")?;
            let target = &channel["target"];
            let node = reference(nodes, &target["node"], "animation target")?;
            ensure!(node.get("matrix").is_none(), "E_ANIMATION: matrix target");
            let path = target["path"]
                .as_str()
                .context("E_ANIMATION: missing path")?;
            ensure!(
                targets.insert((number(&target["node"])?, path)),
                "E_ANIMATION: duplicate target"
            );
            let (components, values) = match path {
                "translation" | "scale" => (3, 1),
                "rotation" => (4, 1),
                "weights" => {
                    let mesh = reference(array(doc, "meshes")?, &node["mesh"], "morph mesh")?;
                    let p = array(mesh, "primitives")?
                        .first()
                        .context("E_MORPH: missing primitive")?;
                    (1, array(p, "targets")?.len())
                }
                _ => bail!("E_ANIMATION: invalid target path"),
            };
            let keys = get(data, &sampler["input"])?;
            let output = get(data, &sampler["output"])?;
            let factor = if sampler["interpolation"] == "CUBICSPLINE" {
                3
            } else {
                1
            };
            let count = keys
                .count
                .checked_mul(values)
                .and_then(|n| n.checked_mul(factor));
            ensure!(
                output.components == components && count == Some(output.count),
                "E_ANIMATION: output shape"
            );
            ensure!(
                output.component_type == 5126
                    || (matches!(path, "weights" | "rotation") && output.normalized),
                "E_ANIMATION: invalid output component type"
            );
            if path == "rotation" && rotations.insert((number(&sampler["output"])?, factor)) {
                // Cubic incoming/outgoing tangents are derivatives, not unit quaternions.
                let tol = match output.component_type {
                    5120 | 5121 => 0.02,
                    _ => 1e-4,
                };
                for i in 0..keys.count {
                    let q = output.values::<4>(factor * i + factor / 2)?;
                    let n = q.into_iter().map(|x| x * x).sum::<f32>();
                    ensure!(
                        (n - 1.).abs() <= tol,
                        "E_ROTATION: invalid quaternion key {i}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// Validate before decoding. Unknown optional extensions are opaque and must
/// remain ineligible for strict mutation until a dedicated policy covers them.
pub fn validate(doc: &Value, bin: &[u8]) -> Result<()> {
    ensure!(
        doc["asset"]["version"] == "2.0",
        "E_VERSION: expected glTF 2.0"
    );
    ensure!(bin.len() <= crate::MAX_BYTES, "E_LIMIT: BIN");
    ensure!(
        array(doc, "extensionsRequired")?.is_empty(),
        "E_EXTENSION_UNSUPPORTED: required extension"
    );
    let bin = match array(doc, "buffers")? {
        [] if bin.is_empty() => bin,
        [buffer] if buffer.get("uri").is_none() => {
            let len = number(&buffer["byteLength"])?;
            ensure!(
                len > 0
                    && len <= bin.len()
                    && bin.len() - len <= 3
                    && bin[len..].iter().all(|&v| v == 0),
                "E_RANGE: buffer byteLength"
            );
            &bin[..len]
        }
        _ => bail!("E_EXTERNAL_UNSUPPORTED: expected one embedded buffer"),
    };
    for v in array(doc, "bufferViews")? {
        view(v, bin)?;
    }
    let mut data = Vec::new();
    let mut visited = 0usize;
    for (i, _) in array(doc, "accessors")?.iter().enumerate() {
        let item = accessor(doc, bin, i).map_err(|e| anyhow::anyhow!("{e} (/accessors/{i})"))?;
        visited = visited
            .checked_add(
                item.count
                    .checked_mul(item.width)
                    .context("E_LIMIT: accessor")?,
            )
            .context("E_LIMIT: accessors")?;
        ensure!(
            visited <= 2 * crate::MAX_BYTES,
            "E_LIMIT: aggregate accessor data"
        );
        if item.component_type == 5126 {
            for row in item.rows() {
                for bytes in row.as_chunks::<4>().0 {
                    ensure!(
                        f32::from_le_bytes(*bytes).is_finite(),
                        "E_NONFINITE: /accessors/{i}"
                    );
                }
            }
        }
        data.push(item);
    }
    hierarchy(doc)?;
    meshes(doc, &data)?;
    motion(doc, &data)?;
    images(doc, bin)?;
    Ok(())
}
