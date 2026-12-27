//! Bounded, copy-on-write edits of skinned bind positions. A candidate is only
//! returned after reloading it and checking every sampled protected vertex.
use crate::{SourceAsset, check_cancel};
use anyhow::{Context, Result, bail, ensure};
use glam::{DVec3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegionEdit {
    /// BLAKE3 of the exact GLB whose accessor and vertex indices are supplied.
    pub expected_hash: String,
    pub accessor: usize,
    pub positions: Vec<VertexEdit>,
    #[serde(default)]
    pub recompute_normals: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexEdit {
    pub vertex: usize,
    /// Absolute bind-space position in metres. Morph deltas stay local.
    pub position: [f32; 3],
}

fn index(x: &Value) -> Result<usize> {
    Ok(usize::try_from(
        x.as_u64().context("E_REFERENCE: expected index")?,
    )?)
}
fn list(x: &Value) -> &[Value] {
    x.as_array().map_or(&[], Vec::as_slice)
}
fn offset(x: &Value) -> Result<usize> {
    x.get("byteOffset")
        .map(index)
        .transpose()
        .map(Option::unwrap_or_default)
}

struct Target<'a> {
    node: usize,
    first: usize,
    primitive: &'a Value,
}

fn target<'a>(doc: &'a Value, info: &Value, id: usize) -> Result<Target<'a>> {
    ensure!(
        info["opaque_chunks"] != true
            && info["opaque_extensions"] != true
            && info["exact_only"] != true,
        "E_UNSUPPORTED_EXTENSION: opaque content cannot be edited"
    );
    for (m, mesh) in list(&doc["meshes"]).iter().enumerate() {
        let mut first = 0usize;
        for p in list(&mesh["primitives"]) {
            let pos = index(&p["attributes"]["POSITION"])?;
            if pos == id {
                let [node] = list(&info["reverse"]["meshes"][m]) else {
                    bail!("E_AMBIGUOUS_REGION: mesh has no unique instance");
                };
                let node = index(node)?;
                ensure!(
                    !doc["nodes"][node]["skin"].is_null(),
                    "E_SKIN: expected a skinned mesh"
                );
                ensure!(
                    p["attributes"].get("TANGENT").is_none()
                        && list(&p["targets"])
                            .iter()
                            .all(|t| t.get("NORMAL").is_none() && t.get("TANGENT").is_none()),
                    "E_DERIVED_UNSUPPORTED: tangent or normal morphs require a separate policy"
                );
                return Ok(Target {
                    node,
                    first,
                    primitive: p,
                });
            }
            first = first
                .checked_add(index(&doc["accessors"][pos]["count"])?)
                .context("E_LIMIT: vertex count")?;
        }
    }
    bail!("E_SELECTION: accessor {id} is not a base POSITION")
}

/// The reference profile refuses conflicting ownership even if two buffer
/// views only overlap through unused bytes. The packed offsets are validated
/// by the production reader and checked again before every write.
struct Channel {
    id: usize,
    start: usize,
    count: usize,
}
impl Channel {
    fn exclusive(doc: &Value, bin: &[u8], info: &Value, id: usize) -> Result<Self> {
        let attr = ronin_gltf::accessor(doc, bin, id)?;
        ensure!(
            attr.components == 3 && attr.component_type == 5126 && attr.count <= 1_000_000,
            "E_ACCESSOR_UNSUPPORTED: require at most 1M VEC3 floats"
        );
        ensure!(
            list(&info["reverse"]["accessors"][id]).len() == 1,
            "E_AMBIGUOUS_REGION: shared accessor {id}"
        );
        let a = &doc["accessors"][id];
        let view = index(&a["bufferView"])?;
        let v = &doc["bufferViews"][view];
        ensure!(
            v.get("byteStride").is_none_or(|v| v == 12),
            "E_ACCESSOR_UNSUPPORTED: interleaving"
        );
        ensure!(
            list(&doc["accessors"])
                .iter()
                .chain(list(&doc["images"]))
                .filter(|x| x["bufferView"] == view)
                .count()
                == 1,
            "E_AMBIGUOUS_REGION: shared buffer view {view}"
        );
        let begin = offset(v)?;
        let end = begin
            .checked_add(index(&v["byteLength"])?)
            .context("E_RANGE: buffer end")?;
        for (i, other) in list(&doc["bufferViews"]).iter().enumerate() {
            if i == view {
                continue;
            }
            let lo = offset(other)?;
            let hi = lo
                .checked_add(index(&other["byteLength"])?)
                .context("E_RANGE: overlapping range")?;
            ensure!(
                lo >= end || hi <= begin,
                "E_AMBIGUOUS_REGION: overlapping buffer views {view} and {i}"
            );
        }
        let start = begin
            .checked_add(offset(a)?)
            .context("E_RANGE: attribute offset")?;
        ensure!(
            start
                .checked_add(attr.count * 12)
                .is_some_and(|n| n <= end && n <= bin.len()),
            "E_RANGE: attribute span"
        );
        Ok(Self {
            id,
            start,
            count: attr.count,
        })
    }
    fn read(&self, bin: &[u8], i: usize) -> DVec3 {
        let at = self.start + i * 12;
        let words = bin[at..at + 12].as_chunks::<4>().0;
        DVec3::from_array(std::array::from_fn(|k| f32::from_le_bytes(words[k]) as f64))
    }
    fn write(&self, bin: &mut [u8], i: usize, point: [f32; 3]) -> Result<()> {
        ensure!(
            i < self.count && point.iter().all(|x| x.is_finite()),
            "E_SELECTION: invalid vertex {i}"
        );
        let at = self.start + i * 12;
        for (dst, value) in bin[at..at + 12]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(point)
        {
            dst.copy_from_slice(&value.to_le_bytes());
        }
        Ok(())
    }
    fn bounds(&self, doc: &mut Value, bin: &[u8], required: bool) {
        let accessor = &mut doc["accessors"][self.id];
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for i in 0..self.count {
            let p = self.read(bin, i);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        for (name, v) in [("min", lo), ("max", hi)] {
            if required || accessor.get(name).is_some() {
                accessor[name] = json!(v.as_vec3().to_array());
            }
        }
    }
}

fn topology(
    doc: &Value,
    bin: &[u8],
    primitive: &Value,
    pos: &Channel,
    edited: &[u8],
    selected: &BTreeSet<usize>,
    normals: bool,
) -> Result<BTreeMap<usize, DVec3>> {
    let indices = if let Some(id) = primitive.get("indices") {
        let data = ronin_gltf::accessor(doc, bin, index(id)?)?;
        ensure!(data.count <= 3_000_000, "E_LIMIT: regional triangle budget");
        data.rows()
            .map(|row| match row.len() {
                1 => Ok(row[0] as u32),
                2 => Ok(u16::from_le_bytes(row.try_into()?) as u32),
                4 => Ok(u32::from_le_bytes(row.try_into()?)),
                _ => bail!("E_FORMAT: invalid index element"),
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        (0..pos.count as u32).collect()
    };
    let mut sums = BTreeMap::new();
    let mut touched = BTreeSet::new();
    for (i, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
        if i % 4096 == 0 {
            check_cancel()?;
        }
        let ids = tri.map(|j| j as usize);
        if !ids.iter().any(|v| selected.contains(v)) {
            continue;
        }
        let normal = |data: &[u8]| {
            let [a, b, c] = ids.map(|v| pos.read(data, v));
            (b - a).cross(c - a)
        };
        ensure!(
            normal(bin).dot(normal(edited)) > 0.,
            "E_GEOMETRY: degenerate or reversed triangle {i}"
        );
        touched.extend(ids);
    }
    ensure!(
        selected.is_subset(&touched),
        "E_SELECTION: unreferenced vertex"
    );
    if normals {
        // Include unchanged faces incident to the affected one-ring.
        for tri in indices.as_chunks::<3>().0 {
            let ids = tri.map(|j| j as usize);
            if !ids.iter().any(|v| touched.contains(v)) {
                continue;
            }
            let [a, b, c] = ids.map(|v| pos.read(edited, v));
            let n = (b - a).cross(c - a);
            for v in ids {
                if touched.contains(&v) {
                    *sums.entry(v).or_insert(DVec3::ZERO) += n;
                }
            }
        }
    }
    Ok(sums)
}

fn pack(doc: &Value, bin: &[u8]) -> Result<Vec<u8>> {
    let mut payload = serde_json::to_vec(doc)?;
    payload.resize(payload.len().next_multiple_of(4), b' ');
    let len = payload
        .len()
        .checked_add(bin.len() + 28)
        .filter(|n| *n <= ronin_gltf::MAX_BYTES)
        .context("E_LIMIT: GLB size")?;
    let mut out = Vec::with_capacity(len);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((len as u32).to_le_bytes());
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(payload);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    Ok(out)
}

fn verify(
    doc: &Value,
    bin: &[u8],
    after: &Value,
    raw: &[u8],
    target: &Target<'_>,
    selected: &BTreeSet<usize>,
) -> Result<Value> {
    let mut samples = vec![(None, 0.)];
    for i in 0..list(&doc["animations"]).len() {
        let keys = ronin_verify::sample_times(doc, bin, i)?;
        ensure!(
            !keys.is_empty() && keys.len() <= 4097 - samples.len(),
            "E_LIMIT: pose samples"
        );
        samples.extend(keys.into_iter().map(|t| (Some(i), t)));
    }
    let mut checks = 0usize;
    let mut max_error = 0f64;
    for &(clip, t) in &samples {
        check_cancel()?;
        let a = ronin_verify::pose(doc, bin, clip, t)?;
        let b = ronin_verify::pose(after, raw, clip, t)?;
        ensure!(
            a.vertices.len() == b.vertices.len() && a.pivots == b.pivots,
            "E_PRESERVATION: hierarchy"
        );
        for (i, (before, after)) in a.vertices.iter().zip(&b.vertices).enumerate() {
            ensure!(
                before.len() == after.len(),
                "E_PRESERVATION: /nodes/{i}/vertex_count"
            );
            for (j, (&p, &q)) in before.iter().zip(after).enumerate() {
                if i == target.node
                    && j.checked_sub(target.first)
                        .is_some_and(|k| selected.contains(&k))
                {
                    continue;
                }
                let error = Vec3::from_array(p)
                    .as_dvec3()
                    .distance(Vec3::from_array(q).as_dvec3());
                ensure!(
                    error <= 1e-5,
                    "E_PRESERVATION: /nodes/{i}/vertices/{j} at {clip:?}/{t}"
                );
                max_error = max_error.max(error);
                checks += 1;
            }
        }
    }
    Ok(
        json!({"sample_count":samples.len(),"protected_vertex_checks":checks,"max_error_m":max_error,"tolerance_m":1e-5}),
    )
}

/// Return the verified GLB and an inspection report. Input bytes stay immutable.
pub fn edit_region(source: &SourceAsset, edit: &RegionEdit) -> Result<(Vec<u8>, Value)> {
    check_cancel()?;
    ensure!(
        edit.expected_hash == source.hash(),
        "E_REVISION_CONFLICT: reload source"
    );
    ensure!(
        (1..=100_000).contains(&edit.positions.len()),
        "E_SELECTION: empty or excessive region"
    );
    let doc = source.json();
    let bin = ronin_gltf::split(source.bytes())?.bin;
    let info = source.inspect()?;
    let target = target(doc, &info, edit.accessor)?;
    let positions = Channel::exclusive(doc, bin, &info, edit.accessor)?;
    let normals = target.primitive["attributes"]
        .get("NORMAL")
        .map(|v| {
            ensure!(
                edit.recompute_normals,
                "E_NORMAL_POLICY: authorize recalculation"
            );
            Channel::exclusive(doc, bin, &info, index(v)?)
        })
        .transpose()?;
    let mut selected = BTreeSet::new();
    let mut candidate = bin.to_vec();
    for change in &edit.positions {
        ensure!(
            selected.insert(change.vertex),
            "E_AMBIGUOUS_REGION: repeated vertex {}",
            change.vertex
        );
        positions.write(&mut candidate, change.vertex, change.position)?;
    }
    ensure!(
        bin != candidate,
        "E_SELECTION: edit does not change any position"
    );
    let mut output = doc.clone();
    positions.bounds(&mut output, &candidate, true);
    let sums = topology(
        doc,
        bin,
        target.primitive,
        &positions,
        &candidate,
        &selected,
        normals.is_some(),
    )?;
    if let Some(normal) = normals {
        for (&i, &total) in &sums {
            normal.write(
                &mut candidate,
                i,
                total
                    .try_normalize()
                    .context("E_GEOMETRY: undefined normal")?
                    .as_vec3()
                    .to_array(),
            )?;
        }
        normal.bounds(&mut output, &candidate, false);
    }
    let result = pack(&output, &candidate)?;
    let (after, raw) = ronin_gltf::borrowed(&result)?;
    ronin_gltf::validate(&after, raw.bin)?;
    ensure!(
        after == output && raw.bin == candidate,
        "E_PRESERVATION: packing mismatch"
    );
    let stats = verify(doc, bin, &after, raw.bin, &target, &selected)?;
    let report = json!({"ok":true,"source_hash":source.hash(),"hash":crate::hash(&result),
        "accessor":edit.accessor,"node":target.node,"changed_vertices":selected,"normals_recomputed":sums.len(),
        "preserved":["topology","joints","weights","animation","local morph deltas"],
        "unverified":["between samples","inter-face intersections"],"metrics":stats});
    Ok((result, report))
}

/// Diagnostics only. Projection never changes an asset or enables topology
/// reduction in the strict path.
pub mod experimental {
    use super::*;
    use glam::DMat4;

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct Point {
        pub position: [f32; 3],
        pub influences: BTreeMap<u16, f32>,
        pub deltas: Vec<[f32; 3]>,
    }

    /// Column-major joint world transform times inverse bind matrix.
    pub struct Sample {
        pub joints: BTreeMap<u16, [f32; 16]>,
        pub morph_weights: Vec<f32>,
    }

    #[derive(Debug, Serialize)]
    pub struct Projection {
        pub distance_m: f64,
        pub status: &'static str,
        pub candidates: Vec<usize>,
        pub barycentric: Option<[f64; 3]>,
        pub point: Option<Point>,
        pub samples: usize,
        pub max_pose_error_m: Option<f64>,
    }

    fn world(p: &Point, sample: &Sample) -> Result<DVec3> {
        ensure!(
            p.deltas.len() == sample.morph_weights.len(),
            "E_MORPH: sample count"
        );
        let mut v = DVec3::from(p.position.map(f64::from));
        for (delta, &amount) in p.deltas.iter().zip(&sample.morph_weights) {
            v += DVec3::from(delta.map(f64::from)) * f64::from(amount);
        }
        let mut result = DVec3::ZERO;
        for (joint, &weight) in &p.influences {
            let matrix = sample
                .joints
                .get(joint)
                .context("E_JOINT: missing pose matrix")?;
            ensure!(
                matrix.iter().all(|v| v.is_finite())
                    && [matrix[3], matrix[7], matrix[11], matrix[15]] == [0., 0., 0., 1.],
                "E_JOINT: expected an affine pose matrix"
            );
            result += DMat4::from_cols_array(&matrix.map(f64::from)).transform_point3(v)
                * f64::from(weight);
        }
        ensure!(result.is_finite(), "E_NONFINITE: posed projection");
        Ok(result)
    }

    fn closest(p: DVec3, tri: [DVec3; 3]) -> Result<(f64, [f64; 3])> {
        let [a, b, c] = tri;
        let ab = b - a;
        let ac = c - a;
        let n = ab.cross(ac);
        let d = n.length_squared();
        ensure!(
            d > 1e-24 * ab.length_squared() * ac.length_squared(),
            "E_GEOMETRY: degenerate projection triangle"
        );
        let wb = (p - a).cross(ac).dot(n) / d;
        let wc = ab.cross(p - a).dot(n) / d;
        let wa = 1. - wb - wc;
        if wa >= 0. && wb >= 0. && wc >= 0. {
            return Ok(((p - (a * wa + b * wb + c * wc)).length(), [wa, wb, wc]));
        }
        // The planar projection falls outside the triangle. Minimize the
        // distance over each closed edge, including its endpoints.
        let mut best = (f64::INFINITY, [0.; 3]);
        for i in 0..3 {
            let j = (i + 1) % 3;
            let edge = tri[j] - tri[i];
            let t = ((p - tri[i]).dot(edge) / edge.length_squared()).clamp(0., 1.);
            let distance = p.distance(tri[i] + t * edge);
            if distance < best.0 {
                best = (distance, [0.; 3]);
                best.1[i] = 1. - t;
                best.1[j] = t;
            }
        }
        Ok(best)
    }

    /// Compare the skinned target to the barycentric interpolation of the
    /// three posed source vertices, which need not coincide near a joint.
    pub fn project(
        source: &[Point],
        triangles: &[[usize; 3]],
        query: [f32; 3],
        poses: &[Sample],
        limit_m: f64,
        tie_m: f64,
    ) -> Result<Projection> {
        ensure!(
            !triangles.is_empty()
                && triangles.len() <= 100_000
                && !source.is_empty()
                && source.len() <= 300_000
                && !poses.is_empty()
                && poses.len() <= 4096,
            "E_LIMIT: projection counts"
        );
        ensure!(
            query.iter().all(|x| x.is_finite())
                && limit_m.is_finite()
                && limit_m >= 0.
                && tie_m.is_finite()
                && tie_m >= 0.,
            "E_CONTRACT: invalid projection query"
        );
        let morphs = source[0].deltas.len();
        for v in source {
            ensure!(
                v.position
                    .iter()
                    .chain(v.deltas.iter().flatten())
                    .all(|x| x.is_finite())
                    && v.deltas.len() == morphs,
                "E_MORPH: incompatible source"
            );
            ensure!(
                v.influences.values().all(|&w| w.is_finite() && w >= 0.)
                    && (v.influences.values().copied().map(f64::from).sum::<f64>() - 1.).abs()
                        <= 1e-5,
                "E_WEIGHT: normalized source required"
            );
        }
        let mut candidates = Vec::with_capacity(triangles.len());
        let mut minimum = f64::INFINITY;
        for (i, tri) in triangles.iter().enumerate() {
            if i % 4096 == 0 {
                check_cancel()?;
            }
            ensure!(
                tri.iter().all(|&v| v < source.len()),
                "E_INDEX: projection triangle {i}"
            );
            let (distance, bary) = closest(
                DVec3::from(query.map(f64::from)),
                tri.map(|v| DVec3::from(source[v].position.map(f64::from))),
            )?;
            minimum = minimum.min(distance);
            candidates.push((i, distance, bary));
        }
        candidates.retain(|(_, d, _)| *d <= limit_m && *d - minimum <= tie_m);
        let mut result = Projection {
            distance_m: minimum,
            status: if candidates.is_empty() {
                "unmatched"
            } else {
                "ambiguous"
            },
            candidates: candidates.iter().map(|v| v.0).collect(),
            barycentric: None,
            point: None,
            samples: 0,
            max_pose_error_m: None,
        };
        let &[(index, _, bary)] = candidates.as_slice() else {
            return Ok(result);
        };
        let corners = triangles[index].map(|i| &source[i]);
        let mut weights = BTreeMap::new();
        let mut deltas = vec![DVec3::ZERO; morphs];
        for (v, t) in corners.iter().zip(bary) {
            for (&joint, &w) in &v.influences {
                *weights.entry(joint).or_insert(0.) += f64::from(w) * t;
            }
            for (total, d) in deltas.iter_mut().zip(&v.deltas) {
                *total += DVec3::from(d.map(f64::from)) * t;
            }
        }
        let sum = weights.values().sum::<f64>();
        let target = Point {
            position: query,
            influences: weights
                .into_iter()
                .filter(|(_, w)| *w > 0.)
                .map(|(joint, w)| (joint, (w / sum) as f32))
                .collect(),
            deltas: deltas.into_iter().map(|d| d.as_vec3().to_array()).collect(),
        };
        let mut maximum = 0f64;
        for pose in poses {
            check_cancel()?;
            let mut expected = DVec3::ZERO;
            for (v, t) in corners.iter().zip(bary) {
                expected += world(v, pose)? * t;
            }
            maximum = maximum.max(expected.distance(world(&target, pose)?));
        }
        result.status = "projected";
        result.point = Some(target);
        result.samples = poses.len();
        result.barycentric = Some(bary);
        result.max_pose_error_m = Some(maximum);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use experimental::{Point, Sample, project};

    fn hero() -> Result<SourceAsset> {
        SourceAsset::parse(ronin_fixtures::generate()?.remove("hero.glb").unwrap())
    }

    fn edit(source: &SourceAsset) -> RegionEdit {
        RegionEdit {
            expected_hash: source.hash().into(),
            accessor: index(&source.json()["meshes"][0]["primitives"][0]["attributes"]["POSITION"])
                .unwrap(),
            positions: vec![VertexEdit {
                vertex: 0,
                position: [0.1, 1.6, 0.04],
            }],
            recompute_normals: false,
        }
    }

    #[test]
    fn bind_edit_preserves_other_bytes_and_world_vertices_even_with_morph_and_skin() -> Result<()> {
        let src = hero()?;
        let request = edit(&src);
        let (bytes, proof) = edit_region(&src, &request)?;
        let updated = SourceAsset::parse(bytes)?;
        let old = ronin_gltf::split(src.bytes())?.bin;
        let new = ronin_gltf::split(updated.bytes())?.bin;
        let pos = Channel::exclusive(src.json(), old, &src.inspect()?, request.accessor)?;
        assert_eq!(&old[..pos.start], &new[..pos.start]);
        assert_eq!(&old[pos.start + 12..], &new[pos.start + 12..]);
        assert_eq!(
            updated.json()["accessors"][request.accessor]["max"][2]
                .as_f64()
                .unwrap() as f32,
            0.04
        );
        assert_eq!(proof["metrics"]["max_error_m"], 0.);
        assert_eq!(proof["metrics"]["sample_count"], 4);
        assert_eq!(proof["metrics"]["protected_vertex_checks"], 60);
        for t in [0., 0.5, 1.] {
            let before = ronin_verify::pose(src.json(), old, Some(0), t)?;
            let after = ronin_verify::pose(updated.json(), new, Some(0), t)?;
            let (s, c) = (std::f32::consts::FRAC_PI_2 * t).sin_cos();
            let z = 0.04 + 0.02 * t;
            let reference = Vec3::new(0.1 * c + z * s, 1.6, -0.1 * s + z * c);
            assert!(reference.distance(Vec3::from_array(after.vertices[2][0])) < 1e-5);
            assert_eq!(before.vertices[2][1..], after.vertices[2][1..]);
            assert_eq!(before.vertices[3..], after.vertices[3..]);
        }
        Ok(())
    }

    #[test]
    fn stale_or_ambiguous_regions_fail_without_writes() -> Result<()> {
        let src = hero()?;
        let original = src.bytes().to_vec();
        let mut request = edit(&src);
        request.expected_hash.clear();
        assert!(
            edit_region(&src, &request)
                .unwrap_err()
                .to_string()
                .contains("E_REVISION_CONFLICT")
        );
        let mut request = edit(&src);
        request.positions.push(request.positions[0].clone());
        assert!(
            edit_region(&src, &request)
                .unwrap_err()
                .to_string()
                .contains("E_AMBIGUOUS_REGION")
        );
        for position in [[f32::NAN, 0., 0.], [-0.1, 1.35, 0.]] {
            let mut request = edit(&src);
            request.positions[0].position = position;
            assert!(edit_region(&src, &request).is_err());
        }
        for table in ["/meshes/0/primitives", "/bufferViews"] {
            let mut doc = src.json().clone();
            let list = doc.pointer_mut(table).unwrap().as_array_mut().unwrap();
            list.push(list[0].clone());
            let aliased = SourceAsset::parse(pack(&doc, ronin_gltf::split(&original)?.bin)?)?;
            let err = edit_region(&aliased, &edit(&aliased))
                .unwrap_err()
                .to_string();
            assert!(err.contains("E_AMBIGUOUS_REGION"), "{err}");
        }
        assert_eq!(src.bytes(), original);
        Ok(())
    }

    #[test]
    fn normal_rebuild_requires_opt_in_and_preserves_untouched_neighborhood() -> Result<()> {
        let base = hero()?;
        let mut bin = ronin_gltf::split(base.bytes())?.bin.to_vec();
        let mut doc = base.json().clone();
        let offset = bin.len();
        let views = doc["bufferViews"].as_array_mut().unwrap();
        let view = views.len();
        views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":72,"target":34962}));
        for _ in 0..6 {
            bin.extend([0f32, 0., 1.].into_iter().flat_map(f32::to_le_bytes));
        }
        doc["buffers"][0]["byteLength"] = json!(bin.len());
        let accessors = doc["accessors"].as_array_mut().unwrap();
        let id = accessors.len();
        accessors.push(json!({"bufferView":view,"componentType":5126,"count":6,"type":"VEC3"}));
        doc["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] = json!(id);
        let src = SourceAsset::parse(pack(&doc, &bin)?)?;
        let mut request = edit(&src);
        assert!(
            edit_region(&src, &request)
                .unwrap_err()
                .to_string()
                .contains("E_NORMAL_POLICY")
        );
        request.recompute_normals = true;
        let (data, report) = edit_region(&src, &request)?;
        let new = ronin_gltf::split(&data)?.bin;
        assert_eq!(report["normals_recomputed"], 4);
        assert_ne!(&new[offset..offset + 12], &bin[offset..offset + 12]);
        assert_eq!(&new[offset + 48..], &bin[offset + 48..]);
        Ok(())
    }

    #[test]
    fn projection_quantifies_pose_error_and_reports_nearby_surfaces() -> Result<()> {
        use glam::Mat4;
        let mut vertices = vec![];
        for z in [0., 0.00001] {
            for (i, position) in [[0., 0., z], [1., 0., z], [0., 1., z]]
                .into_iter()
                .enumerate()
            {
                vertices.push(Point {
                    position,
                    influences: BTreeMap::from([(u16::from(i == 1), 1.)]),
                    deltas: vec![[0., 0., if i == 1 { 0.4 } else { 0. }]],
                });
            }
        }
        let poses = [
            Mat4::IDENTITY,
            Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
        ]
        .map(|joint| Sample {
            joints: BTreeMap::from([
                (0, Mat4::IDENTITY.to_cols_array()),
                (1, joint.to_cols_array()),
            ]),
            morph_weights: vec![1.],
        });
        let query = [0.25, 0.25, 0.];
        let one = [[0, 1, 2]];
        let p = project(&vertices, &one, query, &poses, 0.1, 1e-7)?;
        assert_eq!(p.status, "projected");
        let new = p.point.unwrap();
        assert_eq!(new.influences, BTreeMap::from([(0, 0.75), (1, 0.25)]));
        assert_eq!(new.deltas, [[0., 0., 0.1]]);
        assert!((p.max_pose_error_m.unwrap() - 0.125f64.hypot(0.25)).abs() < 1e-6);
        assert_eq!(p.samples, 2);
        let ambiguous = project(
            &vertices,
            &[[0, 1, 2], [3, 4, 5]],
            query,
            &poses,
            0.1,
            0.00002,
        )?;
        assert_eq!(ambiguous.status, "ambiguous");
        assert!(ambiguous.point.is_none());
        assert_eq!(ambiguous.candidates, [0, 1]);
        let far = project(&vertices, &one, [1.25, 0., 0.], &poses, 0.1, 1e-6)?;
        assert_eq!(far.status, "unmatched");
        assert_eq!(far.distance_m, 0.25);
        assert!(far.point.is_none());
        Ok(())
    }
}
