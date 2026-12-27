use anyhow::Result;
use gltf::binary::Glb;
use ronin_asset::{
    AssetBundle, Influences, Interpolation, Track, TrackValues,
    pbr::{AlphaMode, Filter, Sampler, Wrap},
};
use ronin_asset_io::decode;
use serde_json::{Value, json};
use std::sync::Arc;

fn hero() -> Result<Vec<u8>> {
    Ok(ronin_fixtures::generate()?.remove("hero.glb").unwrap())
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-5, "{a} vs {b}");
}

#[test]
fn authored_and_analytic_glbs_agree_at_rest_and_in_motion() -> Result<()> {
    let bytes = hero()?;
    let a = decode(&bytes)?;
    assert_eq!(a.revision, blake3::hash(&bytes).to_hex().to_string());
    assert_eq!(
        a.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        ["Root", "Head", "Body", "Helmet", "Spare"]
    );
    assert_eq!(a.nodes[3].parent, Some(1));
    assert_eq!(a.nodes[3].mesh, a.nodes[4].mesh);
    assert_eq!(a.meshes.len(), 2);
    assert_eq!(a.nodes[2].skin, Some(0));
    assert_eq!(a.nodes[2].weights, [0.]);
    assert_eq!(a.skins[0].joints, [0, 1]);
    assert_eq!(a.skins[0].inverse_bind_matrices[1][13], -1.5);
    let p = &a.meshes[0].primitives[0];
    assert_eq!(p.influences[0].joints[1], [0, 1, 0, 0]);
    assert_eq!(p.influences[0].weights[1], [0.5, 0.5, 0., 0.]);
    assert_eq!(p.morphs[0].positions[0], [0., 0., 0.02]);
    let texture = a.materials[0].surface.base_color_texture.as_ref().unwrap();
    assert_eq!(texture.sampler.min_filter, Some(Filter::Nearest));
    assert_eq!(texture.sampler.mag_filter, Some(Filter::Nearest));
    let dims = imagesize::blob_size(&texture.image.bytes)?;
    assert_eq!((dims.width, dims.height), (2, 2));
    assert_eq!(a.clips[0].id, "turn");
    let encoded = ronin_gltf::encode(&a)?;
    let b = decode(&encoded)?;
    assert_eq!(a, b);
    assert_eq!(ronin_gltf::encode(&b)?, encoded);
    for t in [0., 0.5, 1.] {
        let pose = b.sample(0, t)?;
        close(pose[2].weights[0], t);
        let world = b.world_matrices(&pose)?;
        close(world[3][13], 1.7);
        close(world[4][12], 0.8);
        let [x, y, z] = b.deformed_positions(&pose, 2, 0)?[0];
        let (sin, cos) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
        close(x, 0.1 * cos + 0.02 * t * sin);
        close(y, 1.6);
        close(z, -0.1 * sin + 0.02 * t * cos);
    }
    Ok(())
}

#[test]
fn all_slots_multiple_uvs_influences_and_curves_roundtrip() -> Result<()> {
    let mut b = decode(&hero()?)?;
    b.revision = "regional-edit-42".into();
    for p in b.meshes.iter_mut().flat_map(|m| &mut m.primitives) {
        p.extra_uvs
            .push(p.uvs.iter().map(|&[u, v]| [v, u]).collect());
        let n = p.positions.len();
        p.normals = vec![[0., 0., 1.]; n];
        p.tangents = vec![[1., 0., 0., -1.]; n];
        if !p.influences.is_empty() {
            p.influences.push(Influences {
                joints: vec![[0; 4]; n],
                weights: vec![[0.; 4]; n],
            });
            p.morphs[0].normals = vec![[0.01, 0., 0.]; n];
            p.morphs[0].tangents = vec![[0., 0.01, 0.]; n];
        }
    }
    let s = &mut b.materials[0].surface;
    let mut tex = s.base_color_texture.clone().unwrap();
    tex.tex_coord = 1;
    tex.sampler = Sampler {
        wrap_s: Wrap::MirroredRepeat,
        wrap_t: Wrap::ClampToEdge,
        mag_filter: Some(Filter::Linear),
        min_filter: Some(Filter::Nearest),
        mip_filter: Some(Filter::Linear),
    };
    s.metallic_roughness_texture = Some(tex.clone());
    s.occlusion_texture = Some(tex.clone());
    s.normal_texture = Some(tex.clone());
    s.emissive_texture = Some(tex);
    s.normal_scale = 0.3;
    s.occlusion_strength = 0.7;
    s.alpha_mode = AlphaMode::Mask;
    s.alpha_cutoff = 0.75;
    s.double_sided = true;
    s.emissive = [0.01, 0.2, 0.04];
    b.clips[0].tracks.push(Track {
        node: 3,
        times: vec![0., 1.],
        interpolation: Interpolation::Step,
        values: TrackValues::Scale(vec![[1.; 3], [2.; 3]]),
    });
    b.clips[0].tracks.push(Track {
        node: 4,
        times: vec![0., 1.],
        interpolation: Interpolation::CubicSpline,
        values: TrackValues::Translation(vec![
            [0.; 3], [1.; 3], [0.; 3], [0.; 3], [3.; 3], [0.; 3],
        ]),
    });
    let x = decode(&ronin_gltf::encode(&b)?)?;
    assert_eq!(x, b);
    let pose = x.sample(0, 0.5)?;
    assert_eq!(pose[3].scale, [1.; 3]);
    assert_eq!(pose[4].translation, [2.; 3]);
    let mut slots = x.materials[0].surface.slots();
    let image = &slots.next().unwrap().image.bytes;
    assert!(slots.all(|slot| Arc::ptr_eq(image, &slot.image.bytes)));
    Ok(())
}

#[test]
fn json_only_scene() -> Result<()> {
    let bundle = AssetBundle {
        revision: "empty".into(),
        ..Default::default()
    };
    assert_eq!(decode(&ronin_gltf::encode(&bundle)?)?, bundle);
    Ok(())
}

fn changed(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Result<Vec<u8>> {
    let mut glb = Glb::from_slice(bytes)?;
    let mut doc = serde_json::from_slice(&glb.json)?;
    edit(&mut doc);
    glb.json = serde_json::to_vec(&doc)?.into();
    Ok(glb.to_vec()?)
}

#[test]
fn malformed_or_out_of_profile_assets_are_rejected() -> Result<()> {
    let files = ronin_fixtures::generate()?;
    for name in [
        "bad-range.glb",
        "unknown-extension.glb",
        "duplicate-names.glb",
    ] {
        assert!(decode(&files[name]).is_err(), "{name}");
    }
    let good = &files["hero.glb"];
    for len in 0..good.len() {
        assert!(decode(&good[..len]).is_err());
    }
    let mut invalid = good.clone();
    invalid[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert!(decode(&invalid).is_err());
    let mut glb = Glb::from_slice(good)?;
    glb.bin.as_mut().unwrap().to_mut()[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode(&glb.to_vec()?).is_err());
    let cases: &[fn(&mut Value)] = &[
        |d| d["extras"] = json!({"ronin":{"revision":"bad","version":2}}),
        |d| d["nodes"][1]["children"] = json!([0]),
        |d| d["nodes"][4]["children"] = json!([1]),
        |d| d["nodes"][0]["matrix"] = json!(vec![0; 16]),
        |d| d["nodes"][3]["mesh"] = json!(usize::MAX),
        |d| d["scenes"][0]["nodes"] = json!([0, 2]),
        |d| d["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(0),
        |d| d["accessors"][0]["count"] = json!(usize::MAX),
        |d| d["accessors"][0]["byteOffset"] = json!(usize::MAX - 3),
        |d| d["accessors"][0]["min"] = json!([0, 0, 0]),
        |d| d["accessors"][0]["normalized"] = json!(true),
        |d| d["buffers"][0]["uri"] = json!("../secret.bin"),
        |d| d["bufferViews"][0]["byteStride"] = json!(8),
        |d| d["skins"][0]["joints"] = json!([0, 99]),
        |d| d["samplers"][0]["minFilter"] = json!(9988),
        |d| d["images"][0]["mimeType"] = json!("image/jpeg"),
        |d| d["textures"][0]["source"] = json!(42),
        |d| d["animations"][0]["samplers"][0]["interpolation"] = json!("CUSTOM"),
        |d| d["animations"][0]["channels"][1]["sampler"] = json!(0),
    ];
    for (i, case) in cases.iter().enumerate() {
        assert!(decode(&changed(good, case)?).is_err(), "case {i}");
    }
    Ok(())
}

#[test]
fn interleaved_normalized_uvs_and_duplicate_keys() -> Result<()> {
    let bytes = hero()?;
    let mut glb = Glb::from_slice(&bytes)?;
    let mut doc: Value = serde_json::from_slice(&glb.json)?;
    let id = doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
        .as_u64()
        .unwrap() as usize;
    let view = doc["accessors"][id]["bufferView"].as_u64().unwrap() as usize;
    let offset = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
    let bin = glb.bin.as_mut().unwrap().to_mut();
    let original = decode(&bytes)?;
    for (i, uv) in original.meshes[0].primitives[0].uvs.iter().enumerate() {
        let start = offset + i * 8 + 4;
        bin[start..start + 2].copy_from_slice(&uv.map(|f| (255. * f) as u8));
    }
    doc["accessors"][id]["byteOffset"] = json!(4);
    doc["accessors"][id]["componentType"] = json!(5121);
    doc["accessors"][id]["normalized"] = json!(true);
    doc["bufferViews"][view]["byteStride"] = json!(8);
    let json = serde_json::to_string(&doc)?;
    glb.json = json.as_bytes().into();
    let new = decode(&glb.to_vec()?)?;
    assert_eq!(new.meshes, original.meshes);
    let duplicate = json.replacen("\"TEXCOORD_0\":", "\"TEXCOORD_0\":0,\"TEXCOORD_0\":", 1);
    glb.json = duplicate.as_bytes().into();
    assert!(decode(&glb.to_vec()?).is_err());
    Ok(())
}
