//! Controlled reconstruction for newly authored geometry. Never use this to
//! round-trip opaque source metadata, skins or animations.
use crate::{MAX_BYTES, borrowed, validate};
use anyhow::{Context, Result, ensure};
use ronin_asset::{
    AssetBundle, Primitive, TrackValues,
    pbr::{AlphaMode, Filter, Sampler, Wrap},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Output {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Output {
    fn push(
        &mut self,
        data: impl ExactSizeIterator<Item = [u8; 4]>,
        count: usize,
        kind: &str,
        component: u32,
        target: Option<u32>,
    ) -> Result<usize> {
        let offset = self.bin.len();
        let size = data
            .len()
            .checked_mul(4)
            .context("E_LIMIT: attribute byte length")?;
        ensure!(size <= MAX_BYTES - offset, "E_LIMIT: binary geometry");
        self.bin.extend(data.flatten());
        let view = self.views.len();
        let mut entry = json!({"buffer":0,"byteOffset":offset,"byteLength":size});
        if let Some(target) = target {
            entry["target"] = json!(target);
        }
        self.views.push(entry);
        self.accessors
            .push(json!({"bufferView":view,"count":count,"type":kind,"componentType":component}));
        Ok(self.accessors.len() - 1)
    }

    fn attribute<const N: usize>(&mut self, values: &[[f32; N]]) -> Result<usize> {
        let kind = match N {
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            _ => anyhow::bail!("E_MESH: unsupported attribute width"),
        };
        self.push(
            values.as_flattened().iter().copied().map(f32::to_le_bytes),
            values.len(),
            kind,
            5126,
            Some(34962),
        )
    }

    fn primitive(&mut self, p: &Primitive) -> Result<Value> {
        let positions = self.attribute(&p.positions)?;
        let bounds = p.bounds()?;
        self.accessors[positions]["min"] = json!(bounds.min);
        self.accessors[positions]["max"] = json!(bounds.max);
        let mut primitive = json!({"attributes":{"POSITION":positions}});
        let attrs = &mut primitive["attributes"];
        if !p.normals.is_empty() {
            attrs["NORMAL"] = json!(self.attribute(&p.normals)?);
        }
        if !p.uvs.is_empty() {
            attrs["TEXCOORD_0"] = json!(self.attribute(&p.uvs)?);
        }
        for (i, uv) in p.extra_uvs.iter().enumerate() {
            attrs[format!("TEXCOORD_{}", i + 1)] = json!(self.attribute(uv)?);
        }
        if !p.tangents.is_empty() {
            attrs["TANGENT"] = json!(self.attribute(&p.tangents)?);
        }
        for (set, influences) in p.influences.iter().enumerate() {
            // Two little-endian u16 joints per four-byte word.
            let words = influences
                .joints
                .as_flattened()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[a, b]| {
                    let [lo, hi] = a.to_le_bytes();
                    let [x, y] = b.to_le_bytes();
                    [lo, hi, x, y]
                });
            let joints = self.push(words, influences.joints.len(), "VEC4", 5123, Some(34962))?;
            attrs[format!("JOINTS_{set}")] = json!(joints);
            attrs[format!("WEIGHTS_{set}")] = json!(self.attribute(&influences.weights)?);
        }
        if !p.morphs.is_empty() {
            let mut morphs = Vec::with_capacity(p.morphs.len());
            for morph in &p.morphs {
                let mut target = json!({});
                for (key, values) in [
                    ("POSITION", &morph.positions),
                    ("NORMAL", &morph.normals),
                    ("TANGENT", &morph.tangents),
                ] {
                    if values.is_empty() {
                        continue;
                    }
                    let id = self.attribute(values)?;
                    target[key] = json!(id);
                    if key == "POSITION" {
                        let mut min = values[0];
                        let mut max = min;
                        for row in values {
                            for i in 0..3 {
                                min[i] = min[i].min(row[i]);
                                max[i] = max[i].max(row[i]);
                            }
                        }
                        self.accessors[id]["min"] = json!(min);
                        self.accessors[id]["max"] = json!(max);
                    }
                }
                morphs.push(target);
            }
            primitive["targets"] = Value::Array(morphs);
        }
        if !p.indices.is_empty() {
            let index = self.push(
                p.indices.iter().copied().map(u32::to_le_bytes),
                p.indices.len(),
                "SCALAR",
                5125,
                Some(34963),
            )?;
            primitive["indices"] = json!(index);
        }
        if let Some(id) = p.material {
            primitive["material"] = json!(id);
        }
        Ok(primitive)
    }

    fn track_data(&mut self, values: &[f32], kind: &str, width: usize) -> Result<usize> {
        self.push(
            values.iter().copied().map(f32::to_le_bytes),
            values.len() / width,
            kind,
            5126,
            None,
        )
    }

    fn motion(&mut self, bundle: &AssetBundle, doc: &mut Value) -> Result<()> {
        let mut skins = Vec::new();
        for s in &bundle.skins {
            let mut skin = json!({"name":s.id,"joints":s.joints});
            if let Some(i) = s.skeleton {
                skin["skeleton"] = json!(i);
            }
            if !s.inverse_bind_matrices.is_empty() {
                let id = self.track_data(s.inverse_bind_matrices.as_flattened(), "MAT4", 16)?;
                skin["inverseBindMatrices"] = json!(id);
            }
            skins.push(skin);
        }
        if !skins.is_empty() {
            doc["skins"] = Value::Array(skins);
        }
        let mut animations = Vec::new();
        for clip in &bundle.clips {
            let mut samplers = Vec::new();
            let mut channels = Vec::new();
            for (i, t) in clip.tracks.iter().enumerate() {
                let input = self.track_data(&t.times, "SCALAR", 1)?;
                self.accessors[input]["min"] = json!([t.times[0]]);
                self.accessors[input]["max"] = json!([t.times[t.times.len() - 1]]);
                let output = match &t.values {
                    TrackValues::Rotation(v) => self.track_data(v.as_flattened(), "VEC4", 4)?,
                    TrackValues::Translation(v) | TrackValues::Scale(v) => {
                        self.track_data(v.as_flattened(), "VEC3", 3)?
                    }
                    TrackValues::Weights(v) => {
                        let width = v[0].len();
                        let count = v
                            .len()
                            .checked_mul(width)
                            .context("E_LIMIT: morph output")?;
                        let values = (0..count).map(|i| v[i / width][i % width].to_le_bytes());
                        self.push(values, count, "SCALAR", 5126, None)?
                    }
                };
                samplers
                    .push(json!({"input":input,"output":output,"interpolation":t.interpolation}));
                channels.push(json!({"sampler":i,"target":{"node":t.node,"path":t.values.path()}}));
            }
            animations.push(json!({"name":clip.id,"samplers":samplers,"channels":channels}));
        }
        if !animations.is_empty() {
            doc["animations"] = Value::Array(animations);
        }
        Ok(())
    }

    fn finish(self, mut doc: Value) -> Result<Vec<u8>> {
        if !self.bin.is_empty() {
            doc["buffers"] = json!([{"byteLength":self.bin.len()}]);
            doc["bufferViews"] = Value::Array(self.views);
            if !self.accessors.is_empty() {
                doc["accessors"] = Value::Array(self.accessors);
            }
        }
        let mut json = serde_json::to_vec(&doc)?;
        json.resize(json.len().next_multiple_of(4), b' ');
        let bin_size = if self.bin.is_empty() {
            0
        } else {
            8 + self.bin.len()
        };
        let len = json
            .len()
            .checked_add(20 + bin_size)
            .filter(|&n| n <= MAX_BYTES)
            .context("E_LIMIT: GLB size")?;
        let mut out = Vec::with_capacity(len);
        out.extend(b"glTF");
        out.extend(2u32.to_le_bytes());
        out.extend((len as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(json);
        if !self.bin.is_empty() {
            // Geometry and encoded images are aligned independently.
            out.extend((self.bin.len() as u32).to_le_bytes());
            out.extend(b"BIN\0");
            out.extend(self.bin);
        }
        let (doc, raw) = borrowed(&out)?;
        validate(&doc, raw.bin)?;
        Ok(out)
    }
}

/// Encode one resource per mesh, preserving node instancing, pivots, IDs and
/// the source's deterministic table order. Reject invalid references up front.
pub fn encode(bundle: &AssetBundle) -> Result<Vec<u8>> {
    bundle.validate()?;
    let mut out = Output::default();
    let mut doc = json!({
        "asset":{"version":"2.0","generator":"Ronin Forge"},
        "extras":{"ronin":{"version":bundle.version,"revision":bundle.revision}},
        "scene":0,"scenes":[{}]
    });
    let mut roots = Vec::new();
    let mut children = vec![Vec::new(); bundle.nodes.len()];
    for (i, node) in bundle.nodes.iter().enumerate() {
        match node.parent {
            Some(parent) => children[parent].push(i),
            None => roots.push(i),
        }
    }
    if !roots.is_empty() {
        doc["scenes"][0]["nodes"] = json!(roots);
        doc["nodes"]=Value::Array(bundle.nodes.iter().zip(children).map(|(n,children)|{
            let mut node=json!({"name":n.id,"translation":n.translation,"rotation":n.rotation,"scale":n.scale});
            if let Some(mesh)=n.mesh {node["mesh"]=json!(mesh);}
            if let Some(skin)=n.skin {node["skin"]=json!(skin);}
            if !n.weights.is_empty(){node["weights"]=json!(n.weights);}
            if !children.is_empty(){node["children"]=json!(children);}
            node
        }).collect());
    }
    if !bundle.meshes.is_empty() {
        let mut meshes = Vec::with_capacity(bundle.meshes.len());
        for mesh in &bundle.meshes {
            let primitives = mesh
                .primitives
                .iter()
                .map(|p| out.primitive(p))
                .collect::<Result<Vec<_>>>()?;
            meshes.push(json!({"name":mesh.id,"primitives":primitives}));
        }
        doc["meshes"] = Value::Array(meshes);
    }
    out.motion(bundle, &mut doc)?;
    materials(bundle, &mut out, &mut doc)?;
    out.finish(doc)
}

fn sampler(s: Sampler) -> Value {
    let wrap = |mode| match mode {
        Wrap::Repeat => 10497,
        Wrap::ClampToEdge => 33071,
        Wrap::MirroredRepeat => 33648,
    };
    let mut entry = json!({"wrapS":wrap(s.wrap_s),"wrapT":wrap(s.wrap_t)});
    let filter = |f| if f == Filter::Nearest { 0 } else { 1 };
    if let Some(f) = s.mag_filter {
        entry["magFilter"] = json!(9728 + filter(f));
    }
    if let Some(f) = s.min_filter {
        let base = s.mip_filter.map_or(9728, |mip| 9984 + 2 * filter(mip));
        entry["minFilter"] = json!(base + filter(f));
    }
    entry
}

fn materials(bundle: &AssetBundle, out: &mut Output, doc: &mut Value) -> Result<()> {
    let mut materials = Vec::new();
    let mut images = Vec::new();
    let mut samplers = Vec::new();
    let mut textures = Vec::new();
    let mut image_refs = BTreeMap::new();
    let mut sampler_refs = BTreeMap::new();
    let mut texture_refs = BTreeMap::new();
    for m in &bundle.materials {
        let s = &m.surface;
        let mut material = json!({"name":m.id,"pbrMetallicRoughness":{
            "baseColorFactor":m.base_color,"metallicFactor":m.metallic,"roughnessFactor":m.roughness}});
        match s.alpha_mode {
            AlphaMode::Auto if m.base_color[3] < 1. => material["alphaMode"] = json!("BLEND"),
            AlphaMode::Blend => material["alphaMode"] = json!("BLEND"),
            AlphaMode::Mask => {
                material["alphaMode"] = json!("MASK");
                material["alphaCutoff"] = json!(s.alpha_cutoff);
            }
            AlphaMode::Opaque | AlphaMode::Auto => {}
        }
        if s.emissive != [0.; 3] {
            material["emissiveFactor"] = json!(s.emissive);
        }
        if s.double_sided {
            material["doubleSided"] = json!(true);
        }
        for (key, slot) in [
            ("baseColorTexture", &s.base_color_texture),
            ("metallicRoughnessTexture", &s.metallic_roughness_texture),
            ("normalTexture", &s.normal_texture),
            ("occlusionTexture", &s.occlusion_texture),
            ("emissiveTexture", &s.emissive_texture),
        ] {
            let Some(slot) = slot else { continue };
            let image = &slot.image;
            ensure!(
                matches!(image.mime_type.as_str(), "image/png" | "image/jpeg"),
                "E_IMAGE_UNSUPPORTED: expected PNG or JPEG"
            );
            let image_key = (&image.mime_type, image.bytes.as_ref());
            let source = match image_refs.get(&image_key) {
                Some(&id) => id,
                None => {
                    let offset = out.bin.len();
                    let len = image.bytes.len();
                    ensure!(len <= MAX_BYTES - offset, "E_LIMIT: embedded texture");
                    let id = images.len();
                    let view = out.views.len();
                    out.bin.extend_from_slice(&image.bytes);
                    out.bin.resize(out.bin.len().next_multiple_of(4), 0);
                    out.views
                        .push(json!({"buffer":0,"byteOffset":offset,"byteLength":len}));
                    images.push(json!({"bufferView":view,"mimeType":image.mime_type}));
                    image_refs.insert(image_key, id);
                    id
                }
            };
            let sampler_id = *sampler_refs.entry(slot.sampler).or_insert_with(|| {
                samplers.push(sampler(slot.sampler));
                samplers.len() - 1
            });
            let texture_id = *texture_refs.entry((source, sampler_id)).or_insert_with(|| {
                textures.push(json!({"source":source,"sampler":sampler_id}));
                textures.len() - 1
            });
            let mut info = json!({"index":texture_id,"texCoord":slot.tex_coord});
            if key == "normalTexture" {
                info["scale"] = json!(s.normal_scale);
            }
            if key == "occlusionTexture" {
                info["strength"] = json!(s.occlusion_strength);
            }
            if matches!(key, "baseColorTexture" | "metallicRoughnessTexture") {
                material["pbrMetallicRoughness"][key] = info;
            } else {
                material[key] = info;
            }
        }
        materials.push(material);
    }
    if !materials.is_empty() {
        doc["materials"] = Value::Array(materials);
    }
    if !images.is_empty() {
        doc["images"] = Value::Array(images);
        doc["samplers"] = Value::Array(samplers);
        doc["textures"] = Value::Array(textures);
    }
    Ok(())
}
