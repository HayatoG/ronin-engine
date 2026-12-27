//! Read-only inspection of a validated glTF document. Bounds come from
//! POSITION metadata and describe the undeformed mesh at the default TRS.
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DQuat, DVec3};
use serde_json::{Value, json};

/// First-import identity. Persist this mapping across subsequent revisions.
pub fn id(kind: &str, hash: &str, index: usize) -> String {
    format!("{kind}_{hash}_{index}")
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn index(value: &Value, len: usize) -> Result<usize> {
    value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n < len)
        .context("E_REFERENCE: invalid index")
}

fn numbers<const N: usize>(value: &Value, fallback: [f64; N]) -> Result<[f64; N]> {
    if value.is_null() {
        return Ok(fallback);
    }
    let entries = list(value);
    ensure!(entries.len() == N, "E_TRANSFORM: invalid vector size");
    let mut result = [0.; N];
    for (out, v) in result.iter_mut().zip(entries) {
        *out = v
            .as_f64()
            .filter(|n| (*n as f32).is_finite())
            .context("E_TRANSFORM: non-finite value")?;
    }
    Ok(result)
}

fn transform(node: &Value) -> Result<DMat4> {
    if !node["matrix"].is_null() {
        return Ok(DMat4::from_cols_array(&numbers(&node["matrix"], [0.; 16])?));
    }
    let q = DQuat::from_array(numbers(&node["rotation"], [0., 0., 0., 1.])?);
    ensure!(
        q.is_normalized() || (q.length() - 1.).abs() < 1e-4,
        "E_TRANSFORM: invalid quaternion"
    );
    Ok(DMat4::from_scale_rotation_translation(
        DVec3::from_array(numbers(&node["scale"], [1.; 3])?),
        q.normalize(),
        DVec3::from_array(numbers(&node["translation"], [0.; 3])?),
    ))
}

#[derive(Clone, Copy)]
struct Bounds {
    min: DVec3,
    max: DVec3,
}

impl Bounds {
    fn positions(accessor: &Value) -> Result<Self> {
        ensure!(
            !accessor["min"].is_null() && !accessor["max"].is_null(),
            "E_BOUNDS: missing POSITION extrema"
        );
        let min = DVec3::from_array(numbers(&accessor["min"], [0.; 3])?);
        let max = DVec3::from_array(numbers(&accessor["max"], [0.; 3])?);
        ensure!(min.cmple(max).all(), "E_BOUNDS: inverted extrema");
        Ok(Self { min, max })
    }

    fn extend(self, bounds: &mut Option<Self>) {
        let old = bounds.get_or_insert(self);
        old.min = old.min.min(self.min);
        old.max = old.max.max(self.max);
    }

    fn world(self, m: DMat4) -> Result<Self> {
        // A rotated box can have extrema at any of its eight corners.
        let mut result = None;
        for x in [self.min.x, self.max.x] {
            for y in [self.min.y, self.max.y] {
                for z in [self.min.z, self.max.z] {
                    let p = m.transform_point3(DVec3::new(x, y, z));
                    ensure!(
                        p.as_vec3().is_finite(),
                        "E_BOUNDS: non-representable position"
                    );
                    Self { min: p, max: p }.extend(&mut result);
                }
            }
        }
        result.context("E_BOUNDS: empty bounds")
    }

    fn report(self, space: &str) -> Value {
        json!({"min":self.min.to_array(),"max":self.max.to_array(),"space":space,"pose":"rest_undeformed"})
    }
}

pub(crate) fn has_extensions(doc: &Value) -> bool {
    ["extensionsUsed", "extensionsRequired"].iter().any(|key| {
        doc.get(key)
            .is_some_and(|v| v.as_array().is_none_or(|items| !items.is_empty()))
    }) || extensions(doc)
}

fn extensions(value: &Value) -> bool {
    match value {
        Value::Object(obj) => obj.iter().any(|(key, v)| match key.as_str() {
            "extras" => false,
            "extensions" => v.as_object().is_none_or(|m| !m.is_empty()),
            _ => extensions(v),
        }),
        Value::Array(values) => values.iter().any(extensions),
        _ => false,
    }
}

struct Reverse {
    meshes: Vec<Vec<usize>>,
    materials: Vec<Vec<String>>,
    accessors: Vec<Vec<String>>,
    joints: Vec<Vec<usize>>,
    animations: Vec<Vec<String>>,
    skins: Vec<Vec<usize>>,
}

impl Reverse {
    fn accessor(&mut self, value: &Value, path: String) -> Result<usize> {
        let idx = index(value, self.accessors.len())?;
        self.accessors[idx].push(path);
        Ok(idx)
    }
    fn build(doc: &Value) -> Result<Self> {
        let nodes = list(&doc["nodes"]);
        let skins = list(&doc["skins"]);
        let mut rev = Self {
            meshes: vec![vec![]; list(&doc["meshes"]).len()],
            materials: vec![vec![]; list(&doc["materials"]).len()],
            accessors: vec![vec![]; list(&doc["accessors"]).len()],
            joints: vec![vec![]; nodes.len()],
            animations: vec![vec![]; nodes.len()],
            skins: vec![vec![]; skins.len()],
        };
        for (i, n) in nodes.iter().enumerate() {
            if let Some(m) = n.get("mesh") {
                let idx = index(m, rev.meshes.len())?;
                rev.meshes[idx].push(i);
            }
            if let Some(s) = n.get("skin") {
                rev.skins[index(s, skins.len())?].push(i);
            }
        }
        for (i, s) in skins.iter().enumerate() {
            for joint in list(&s["joints"]) {
                rev.joints[index(joint, nodes.len())?].push(i);
            }
            if let Some(ibm) = s.get("inverseBindMatrices") {
                rev.accessor(ibm, format!("/skins/{i}/inverseBindMatrices"))?;
            }
        }
        for (i, a) in list(&doc["animations"]).iter().enumerate() {
            for (j, ch) in list(&a["channels"]).iter().enumerate() {
                if let Some(n) = ch["target"].get("node") {
                    rev.animations[index(n, nodes.len())?]
                        .push(format!("/animations/{i}/channels/{j}"));
                }
            }
            for (j, sampler) in list(&a["samplers"]).iter().enumerate() {
                for key in ["input", "output"] {
                    rev.accessor(&sampler[key], format!("/animations/{i}/samplers/{j}/{key}"))?;
                }
            }
        }
        Ok(rev)
    }

    fn reason(&self, i: usize, n: &Value, opaque: bool) -> Result<Option<&'static str>> {
        Ok(if opaque {
            Some("E_UNSUPPORTED_EXTENSION")
        } else if n["mesh"].is_null() || !list(&n["extras"]["merged_regions"]).is_empty() {
            Some("E_SELECTION_REQUIRES_REGION")
        } else if !n["skin"].is_null() {
            Some("E_SKINNED_EDIT_UNSUPPORTED")
        } else if !self.joints[i].is_empty() {
            Some("E_JOINT_TARGET")
        } else if !self.animations[i].is_empty() {
            Some("E_ANIMATED_TARGET")
        } else if !list(&n["children"]).is_empty() {
            Some("E_NON_LEAF")
        } else if !n["matrix"].is_null() {
            Some("E_MATRIX_TARGET")
        } else if numbers(&n["scale"], [1.; 3])?
            .iter()
            .any(|v| (*v as f32) <= 0.)
        {
            Some("E_INVALID_SCALE")
        } else {
            None
        })
    }
}

fn mesh_info(
    doc: &Value,
    rev: &mut Reverse,
    i: usize,
    mesh: &Value,
) -> Result<(Option<Bounds>, u64)> {
    let accessors = list(&doc["accessors"]);
    let mut bounds = None;
    let mut total = 0u64;
    for (j, p) in list(&mesh["primitives"]).iter().enumerate() {
        let path = format!("/meshes/{i}/primitives/{j}");
        if let Some(material) = p.get("material") {
            let idx = index(material, rev.materials.len())?;
            rev.materials[idx].push(path.clone());
        }
        let attrs = p["attributes"].as_object().context("E_ATTRIBUTES")?;
        for (name, idx) in attrs {
            rev.accessor(idx, format!("{path}/attributes/{name}"))?;
        }
        for (k, target) in list(&p["targets"]).iter().enumerate() {
            for (name, idx) in target.as_object().context("E_MORPH")? {
                rev.accessor(idx, format!("{path}/targets/{k}/{name}"))?;
            }
        }
        let pos = index(&p["attributes"]["POSITION"], accessors.len())?;
        Bounds::positions(&accessors[pos])?.extend(&mut bounds);
        let idx = match p.get("indices") {
            Some(v) => rev.accessor(v, format!("{path}/indices"))?,
            None => pos,
        };
        let count = accessors[idx]["count"]
            .as_u64()
            .context("E_ACCESSOR_COUNT")?;
        let tris = match p["mode"].as_u64().unwrap_or(4) {
            4 => count / 3,
            5 | 6 => count.saturating_sub(2),
            _ => 0,
        };
        total = total.checked_add(tris).context("E_LIMIT: triangle count")?;
    }
    Ok((bounds, total))
}

fn catalog(doc: &Value, hash: &str, key: &str, kind: &str) -> Vec<Value> {
    list(&doc[key])
        .iter()
        .enumerate()
        .map(|(i, item)| {
            json!({
                "id":id(kind,hash,i),"index":i,"name":item["name"],"path":format!("/{key}/{i}")
            })
        })
        .collect()
}

/// Inspect validated references without loading image or vertex buffers.
/// Reverse tables are indexed by the original glTF resource number.
pub fn inspect(doc: &Value, hash: &str) -> Result<Value> {
    let source_nodes = list(&doc["nodes"]);
    ensure!(source_nodes.len() <= 100_000, "E_LIMIT: node count");
    let opaque = has_extensions(doc);
    let mut rev = Reverse::build(doc)?;
    let mut meshes = catalog(doc, hash, "meshes", "mesh");
    let mut data = Vec::new();
    let mut triangles = 0u64;
    for (i, m) in list(&doc["meshes"]).iter().enumerate() {
        let (bounds, count) = mesh_info(doc, &mut rev, i, m)?;
        triangles = triangles
            .checked_add(count)
            .context("E_LIMIT: mesh triangles")?;
        meshes[i]["aabb_local"] = json!(bounds.map(|b| b.report("local")));
        meshes[i]["triangles"] = json!(count);
        data.push((bounds, count));
    }
    let mut parents = vec![None; source_nodes.len()];
    for (i, n) in source_nodes.iter().enumerate() {
        for child in list(&n["children"]) {
            let j = index(child, parents.len())?;
            ensure!(
                parents[j].replace(i).is_none(),
                "E_HIERARCHY: multiple parents"
            );
        }
    }
    let mut nodes = catalog(doc, hash, "nodes", "node");
    let mut pending: Vec<_> = parents
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.is_none().then_some((i, DMat4::IDENTITY, 1)))
        .collect();
    let mut global = None;
    let mut instance_triangles = 0u64;
    let mut visited = 0;
    while let Some((i, parent, depth)) = pending.pop() {
        ensure!(depth <= 256, "E_LIMIT: hierarchy depth");
        visited += 1;
        let n = &source_nodes[i];
        let world = parent * transform(n)?;
        ensure!(world.as_mat4().is_finite(), "E_TRANSFORM: world overflow");
        for child in list(&n["children"]) {
            pending.push((index(child, source_nodes.len())?, world, depth + 1));
        }
        let reason = rev.reason(i, n, opaque)?;
        let (local, count) = if let Some(m) = n.get("mesh") {
            data[index(m, data.len())?]
        } else {
            (None, 0)
        };
        let bounds = local.map(|b| b.world(world)).transpose()?;
        if let Some(b) = bounds {
            b.extend(&mut global)
        }
        instance_triangles = instance_triangles
            .checked_add(count)
            .context("E_LIMIT: instance triangles")?;
        let node = &mut nodes[i];
        node["parent"] = json!(parents[i]);
        node["mesh"] = n["mesh"].clone();
        node["skin"] = n["skin"].clone();
        node["eligible"] = json!(reason.is_none());
        node["reason"] = json!(reason);
        node["triangles"] = json!(count);
        node["aabb_local"] = json!(local.map(|b| b.report("local")));
        node["aabb_global"] = json!(bounds.map(|b| b.report("global")));
    }
    ensure!(visited == source_nodes.len(), "E_HIERARCHY: cycle");
    let mut scenes = catalog(doc, hash, "scenes", "scene");
    for (scene, source) in scenes.iter_mut().zip(list(&doc["scenes"])) {
        scene["nodes"] = source["nodes"].clone();
    }
    Ok(json!({
        "source_hash":hash,"nodes":nodes,"meshes":meshes,"triangles":triangles,"instance_triangles":instance_triangles,
        "aabb_global":global.map(|b|b.report("global")),"scenes":scenes,"default_scene":doc["scene"],
        "opaque_extensions":opaque,"extensions_used":doc["extensionsUsed"],
        "materials":catalog(doc,hash,"materials","material"),
        "skins":catalog(doc,hash,"skins","skin"),
        "clips":catalog(doc,hash,"animations","animation"),
        "reverse":{"meshes":rev.meshes,"materials":rev.materials,"accessors":rev.accessors,"joints":rev.joints,"animations":rev.animations,"skins":rev.skins}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> Value {
        json!({
            "nodes":[
                {"name":"Helmet","mesh":0,"translation":[1,0,0]},
                {"name":"Helmet","mesh":0,"scale":[2,1,1]},
                {"name":"Head","children":[0],"translation":[0,2,0],
                    "rotation":[0,0,std::f64::consts::FRAC_1_SQRT_2,std::f64::consts::FRAC_1_SQRT_2]},
                {"name":"Body","mesh":0,"skin":0}
            ],
            "meshes":[{"primitives":[
                {"indices":1,"attributes":{"POSITION":0},"material":0},
                {"attributes":{"POSITION":2},"material":0}
            ]}],
            "accessors":[
                {"count":4,"min":[0,0,-1],"max":[2,1,0]},
                {"count":6},
                {"count":3,"min":[0,-1,0],"max":[1,0,1]},
                {"count":1},{"count":2},{"count":2}
            ],
            "materials":[{"name":"wood"}],
            "skins":[{"joints":[2],"inverseBindMatrices":3}],
            "animations":[{"name":"turn","channels":[{"target":{"node":2,"path":"rotation"}}],
                "samplers":[{"input":4,"output":5}]}],
            "scenes":[{"nodes":[1,2,3]}],"scene":0
        })
    }

    #[test]
    fn reverse_indices_and_rotated_bounds_use_original_order() -> Result<()> {
        let mut source = scene();
        let doc = inspect(&source, "a")?;
        let nodes = &doc["nodes"];
        assert_ne!(nodes[0]["id"], nodes[1]["id"]);
        assert_eq!(nodes[0]["id"], id("node", "a", 0));
        assert_eq!(nodes[0]["path"], "/nodes/0");
        assert_eq!(nodes[0]["parent"], 2);
        assert_eq!(nodes[0]["eligible"], true);
        assert_eq!(nodes[1]["eligible"], true);
        assert_eq!(nodes[3]["reason"], "E_SKINNED_EDIT_UNSUPPORTED");
        assert_eq!(doc["triangles"], 3);
        assert_eq!(doc["instance_triangles"], 9);
        assert_eq!(doc["reverse"]["meshes"][0], json!([0, 1, 3]));
        assert_eq!(doc["reverse"]["joints"][2], json!([0]));
        assert_eq!(
            doc["reverse"]["accessors"][5][0],
            "/animations/0/samplers/0/output"
        );
        assert_eq!(doc["reverse"]["materials"][0][1], "/meshes/0/primitives/1");
        assert_eq!(doc["clips"][0]["name"], "turn");
        for (key, expected) in [("min", [-1., 3., -1.]), ("max", [1., 5., 1.])] {
            let actual = numbers(&nodes[0]["aabb_global"][key], [0.; 3])?;
            for (v, w) in actual.into_iter().zip(expected) {
                assert!((v - w).abs() < 1e-6);
            }
        }
        source["nodes"][0]["name"] = json!("Renamed");
        assert_eq!(inspect(&source, "a")?["nodes"][0]["id"], nodes[0]["id"]);
        Ok(())
    }

    #[test]
    fn rejects_incompatible_targets_without_blocking_an_animated_parent() -> Result<()> {
        let mut source = scene();
        source["nodes"][3]["extras"] = json!({"merged_regions":["Helmet"]});
        source["nodes"][1]["scale"] = json!([-1, 1, 1]);
        let doc = inspect(&source, "a")?;
        assert_eq!(doc["nodes"][3]["reason"], "E_SELECTION_REQUIRES_REGION");
        assert_eq!(doc["nodes"][1]["reason"], "E_INVALID_SCALE");
        assert_eq!(doc["nodes"][0]["eligible"], true);
        source["animations"][0]["channels"][0]["target"]["node"] = json!(0);
        assert_eq!(
            inspect(&source, "a")?["nodes"][0]["reason"],
            "E_ANIMATED_TARGET"
        );
        source["nodes"][0]["extensions"] = json!({"VENDOR_unknown":{}});
        assert_eq!(
            inspect(&source, "a")?["nodes"][0]["reason"],
            "E_UNSUPPORTED_EXTENSION"
        );
        Ok(())
    }

    #[test]
    fn rejects_cycles_and_unbounded_counts() {
        let mut source = scene();
        source["nodes"][0]["children"] = json!([2]);
        assert!(inspect(&source, "a").is_err());
        let mut source = scene();
        source["accessors"][1]["count"] = json!(u64::MAX);
        assert!(inspect(&source, "a").is_err());
    }
}
