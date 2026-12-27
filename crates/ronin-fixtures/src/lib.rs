//! Analytic authoring fixtures. Packing is independent of the Forge writer.
use std::collections::BTreeMap;

use anyhow::Result;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use serde_json::{Value, json};

pub fn generate() -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    let (mut doc, bin) = scene(false)?;
    files.insert("hero.glb".into(), encode(&doc, &bin)?);

    let mut duplicates = doc.clone();
    duplicates["nodes"][4]["name"] = json!("Helmet");
    files.insert("duplicate-names.glb".into(), encode(&duplicates, &bin)?);

    let mut invalid = doc.clone();
    invalid["bufferViews"][0]["byteOffset"] = json!(bin.len().next_multiple_of(4));
    files.insert("bad-range.glb".into(), encode(&invalid, &bin)?);

    doc["extensionsUsed"] = json!(["RONIN_unknown"]);
    doc["nodes"][3]["extensions"] = json!({"RONIN_unknown":{"opaque":[3,1,4]}});
    files.insert("unknown-extension.glb".into(), encode(&doc, &bin)?);

    let (merged, bin) = scene(true)?;
    files.insert("helmet-merged.glb".into(), encode(&merged, &bin)?);
    Ok(files)
}

#[derive(Default)]
struct Data {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Data {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        let mut view =
            json!({"buffer":0, "byteOffset": self.bytes.len(), "byteLength":bytes.len()});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.views.push(view);
        self.bytes.extend(bytes);
        self.views.len() - 1
    }

    fn accessor(&mut self, view: usize, count: usize, kind: &str, component: u32) -> usize {
        self.accessors.push(
            json!({"bufferView":view, "componentType":component, "count":count, "type":kind}),
        );
        self.accessors.len() - 1
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]], vertex: bool, bounds: bool) -> usize {
        let bytes = data
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect::<Vec<_>>();
        let view = self.view(&bytes, vertex.then_some(34962));
        let kind = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            16 => "MAT4",
            _ => unreachable!(),
        };
        let index = self.accessor(view, data.len(), kind, 5126);
        if bounds {
            let mut lo = [f32::INFINITY; N];
            let mut hi = [f32::NEG_INFINITY; N];
            for point in data {
                for i in 0..N {
                    lo[i] = lo[i].min(point[i]);
                    hi[i] = hi[i].max(point[i]);
                }
            }
            self.accessors[index]["min"] = json!(&lo[..]);
            self.accessors[index]["max"] = json!(&hi[..]);
        }
        index
    }

    fn primitive(&mut self, positions: &[[f32; 3]], uv: &[[f32; 2]], indices: &[u16]) -> Value {
        let position = self.floats(positions, true, true);
        let tex = self.floats(uv, true, false);
        let bytes = indices
            .iter()
            .flat_map(|i| i.to_le_bytes())
            .collect::<Vec<_>>();
        let index_view = self.view(&bytes, Some(34963));
        let indices = self.accessor(index_view, indices.len(), "SCALAR", 5123);
        json!({"attributes":{"POSITION":position,"TEXCOORD_0":tex},"indices":indices,"material":0})
    }
}

fn scene(merged: bool) -> Result<(Value, Vec<u8>)> {
    let mut data = Data::default();
    let shell = [
        [0.1, 0., 0.],
        [-0.12, 0., 0.02],
        [-0.08, 0., -0.1],
        [0.09, 0., -0.1],
        [0.015, 0.12, -0.02],
    ];
    let shell_uv = [[1., 1.], [0., 1.], [0., 0.], [1., 0.], [0.5, 0.5]];
    let shell_indices = [0, 4, 1, 1, 4, 2, 2, 4, 3, 3, 4, 0, 0, 1, 2, 0, 2, 3];
    let mut body = vec![
        [0.1, 1.6, 0.],
        [-0.1, 1.35, 0.],
        [0.14, 1.35, 0.],
        [-0.085, 1.65, 0.],
        [-0.22, 0., -0.03],
        [0.15, 0., 0.],
    ];
    let mut uv = vec![[1., 0.], [0., 0.2], [1., 0.2], [0., 0.], [0., 1.], [1., 1.]];
    let mut triangles = vec![0, 3, 1, 0, 1, 2, 1, 4, 5, 1, 5, 2];
    if merged {
        let offset = u16::try_from(body.len())?;
        triangles.extend(shell_indices.map(|i| i + offset));
        body.extend(shell.map(|[x, y, z]| [x, y + 1.7, z]));
        uv.extend(shell_uv);
    }
    let mut primitive = data.primitive(&body, &uv, &triangles);
    let mut joints = Vec::new();
    let mut weights = Vec::new();
    for vertex in 0..body.len() {
        let (influences, amount) = match vertex {
            1 | 2 => ([0, 1, 0, 0], [0.5, 0.5, 0., 0.]),
            4 | 5 => ([0, 0, 0, 0], [1., 0., 0., 0.]),
            _ => ([1, 0, 0, 0], [1., 0., 0., 0.]),
        };
        joints.extend(influences);
        weights.push(amount);
    }
    let view = data.view(&joints, Some(34962));
    primitive["attributes"]["JOINTS_0"] = json!(data.accessor(view, body.len(), "VEC4", 5121));
    primitive["attributes"]["WEIGHTS_0"] = json!(data.floats(&weights, true, false));
    let mut deltas = vec![[0.; 3]; body.len()];
    deltas[0][2] = 0.02;
    primitive["targets"] = json!([{"POSITION":data.floats(&deltas,true,true)}]);

    let mut meshes = vec![
        json!({"name":"Face and torso","primitives":[primitive],"weights":[0.],"extras":{"targetNames":["Smile"]}}),
    ];
    let mut nodes = vec![
        json!({"name":"Root","children":[1]}),
        json!({"name":"Head","translation":[0,1.5,0]}),
        json!({"name":"Body","mesh":0,"skin":0}),
    ];
    let mut roots = vec![0, 2];
    if merged {
        nodes[2]["extras"] = json!({"merged_regions":["Helmet"]});
    } else {
        meshes.push(
            json!({"name":"Shell","primitives":[data.primitive(&shell,&shell_uv,&shell_indices)]}),
        );
        nodes[1]["children"] = json!([3]);
        nodes.push(json!({"name":"Helmet","mesh":1,"translation":[0,0.2,0],"scale":[1,1,1]}));
        nodes.push(json!({"name":"Spare","mesh":1,"translation":[0.8,1.7,0]}));
        roots.push(4);
    }

    let identity = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    let mut head = identity;
    head[13] = -1.5;
    let bind = data.floats(&[identity, head], false, false);
    let times = data.floats(&[[0.], [1.]], false, true);
    let q = std::f32::consts::FRAC_1_SQRT_2;
    let rotations = data.floats(&[[0., 0., 0., 1.], [0., q, 0., q]], false, false);
    let expression = data.floats(&[[0.], [1.]], false, false);
    let mut png = vec![];
    PngEncoder::new(&mut png).write_image(
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0],
        2,
        2,
        ExtendedColorType::Rgb8,
    )?;
    let image = data.view(&png, None);
    Ok((
        json!({
            "asset":{"version":"2.0","generator":"Ronin analytic fixtures"},
            "scene":0,"scenes":[{"nodes":roots}],"nodes":nodes,"meshes":meshes,
            "skins":[{"name":"Rig","joints":[0,1],"skeleton":0,"inverseBindMatrices":bind}],
            "animations":[{"name":"turn","channels":[
                {"sampler":0,"target":{"node":1,"path":"rotation"}},
                {"sampler":1,"target":{"node":2,"path":"weights"}}
            ],"samplers":[
                {"input":times,"output":rotations,"interpolation":"LINEAR"},
                {"input":times,"output":expression,"interpolation":"LINEAR"}
            ]}],
            "materials":[{"name":"Corners","pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0.0,"roughnessFactor":0.7}}],
            "textures":[{"sampler":0,"source":0}],"samplers":[{"magFilter":9728,"minFilter":9728}],
            "images":[{"bufferView":image,"mimeType":"image/png"}],
            "buffers":[{"byteLength":data.bytes.len()}],"bufferViews":data.views,"accessors":data.accessors
        }),
        data.bytes,
    ))
}

fn encode(doc: &Value, bin: &[u8]) -> Result<Vec<u8>> {
    let mut out = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
    let mut canonical = doc.clone();
    canonical.sort_all_objects();
    let mut json = serde_json::to_vec(&canonical)?;
    json.resize(json.len().next_multiple_of(4), b' ');
    out.extend(u32::try_from(json.len())?.to_le_bytes());
    out.extend(b"JSON");
    out.extend(json);
    out.extend(u32::try_from(bin.len().next_multiple_of(4))?.to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out.resize(out.len().next_multiple_of(4), 0);
    let len = u32::try_from(out.len())?;
    out[8..12].copy_from_slice(&len.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corpus_matches_manifest_and_is_repeatable() -> Result<()> {
        let manifest: Value =
            serde_json::from_str(include_str!("../../../fixtures/manifest.json"))?;
        let corpus = generate()?;
        assert_eq!(corpus, generate()?);
        assert_eq!(manifest["files"].as_object().unwrap().len(), corpus.len());
        for (name, bytes) in corpus {
            assert_eq!(
                manifest["files"][&name]["blake3"],
                blake3::hash(&bytes).to_string(),
                "{name}"
            );
            assert_eq!(
                u32::from_le_bytes(bytes[8..12].try_into()?) as usize,
                bytes.len()
            );
        }
        Ok(())
    }

    #[test]
    fn texture_has_four_distinct_corners() -> Result<()> {
        let (doc, bin) = scene(false)?;
        let index = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
        let view = &doc["bufferViews"][index];
        let offset = view["byteOffset"].as_u64().unwrap() as usize;
        let size = view["byteLength"].as_u64().unwrap() as usize;
        let image = image::load_from_memory(&bin[offset..offset + size])?.into_rgb8();
        assert_eq!(image.dimensions(), (2, 2));
        assert_eq!(
            image.as_raw(),
            &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]
        );
        Ok(())
    }
}
