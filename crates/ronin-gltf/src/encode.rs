//! Controlled reconstruction for newly authored geometry. Never use this to
//! round-trip opaque source metadata, skins or animations.
use crate::{MAX_BYTES, borrowed, validate};
use anyhow::{Context, Result, ensure};
use ronin_asset::{AssetBundle, Primitive};
use serde_json::{Value, json};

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
        indices: bool,
    ) -> Result<usize> {
        let offset = self.bin.len();
        let size = data
            .len()
            .checked_mul(4)
            .context("E_LIMIT: attribute byte length")?;
        ensure!(size <= MAX_BYTES - offset, "E_LIMIT: binary geometry");
        self.bin.extend(data.flatten());
        let target = if indices { 34963 } else { 34962 };
        let component = if indices { 5125 } else { 5126 };
        let view = self.views.len();
        self.views
            .push(json!({"buffer":0,"byteOffset":offset,"byteLength":size,"target":target}));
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
            false,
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
        if !p.tangents.is_empty() {
            attrs["TANGENT"] = json!(self.attribute(&p.tangents)?);
        }
        if !p.indices.is_empty() {
            let index = self.push(
                p.indices.iter().copied().map(u32::to_le_bytes),
                p.indices.len(),
                "SCALAR",
                true,
            )?;
            primitive["indices"] = json!(index);
        }
        if let Some(id) = p.material {
            primitive["material"] = json!(id);
        }
        Ok(primitive)
    }

    fn finish(self, mut doc: Value) -> Result<Vec<u8>> {
        if !self.bin.is_empty() {
            doc["buffers"] = json!([{"byteLength":self.bin.len()}]);
            doc["bufferViews"] = Value::Array(self.views);
            doc["accessors"] = Value::Array(self.accessors);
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
            // Every emitted component is four bytes, so BIN is already aligned.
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
    if !bundle.materials.is_empty() {
        doc["materials"]=Value::Array(bundle.materials.iter().map(|m|{
            let mut material=json!({"name":m.id,"pbrMetallicRoughness":{"baseColorFactor":m.base_color,"metallicFactor":m.metallic,"roughnessFactor":m.roughness}});
            if m.base_color[3]<1. {material["alphaMode"]=json!("BLEND");}
            material
        }).collect());
    }
    out.finish(doc)
}
