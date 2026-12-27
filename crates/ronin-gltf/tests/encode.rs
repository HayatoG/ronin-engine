use anyhow::Result;
use ronin_asset::{AssetBundle, Material, Mesh, Node, Primitive};
use ronin_gltf::{accessor, borrowed, encode, validate};
use serde_json::json;

fn scene() -> AssetBundle {
    let p = Primitive {
        positions: vec![[-1., -2., 0.], [1., -2., 0.], [0., 3., 0.]],
        normals: vec![[0., 0., 1.]; 3],
        tangents: vec![[1., 0., 0., 1.]; 3],
        uvs: vec![[0., 0.], [1., 0.], [0.5, 1.]],
        indices: vec![0, 1, 2],
        extra_uvs: vec![],
        material: Some(0),
        ..Default::default()
    };
    AssetBundle {
        revision: "r001".into(),
        nodes: vec![
            Node {
                id: "wing".into(),
                parent: Some(1),
                mesh: Some(0),
                translation: [2., 0., 0.],
                ..Default::default()
            },
            Node {
                id: "hinge".into(),
                scale: [2., 1., 1.],
                translation: [-1., 0., 0.],
                ..Default::default()
            },
            Node {
                id: "twin".into(),
                mesh: Some(0),
                ..Default::default()
            },
        ],
        meshes: vec![Mesh {
            id: "triangle".into(),
            primitives: vec![p],
        }],
        materials: vec![Material {
            id: "brass".into(),
            metallic: 0.8,
            roughness: 0.25,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn stable_triangle_output_has_one_shared_mesh_and_local_bounds() -> Result<()> {
    let b = scene();
    let bounds = b.node_bounds()?;
    assert_eq!(bounds[0].unwrap().min, [1., -2., 0.]);
    assert_eq!(bounds[0].unwrap().max, [5., 3., 0.]);
    assert!(bounds[1].is_none());
    let glb = encode(&b)?;
    assert_eq!(glb, encode(&b)?);
    let (doc, raw) = borrowed(&glb)?;
    validate(&doc, raw.bin)?;
    assert_eq!(doc["nodes"][0]["name"], "wing");
    assert_eq!(doc["nodes"][1]["children"], json!([0]));
    assert_eq!(doc["scenes"][0]["nodes"], json!([1, 2]));
    assert_eq!(doc["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(doc["nodes"][0]["mesh"], doc["nodes"][2]["mesh"]);
    assert_eq!(doc["meshes"][0]["name"], "triangle");
    assert_eq!(doc["materials"][0]["name"], "brass");
    assert_eq!(doc["accessors"][0]["min"], json!([-1., -2., 0.]));
    assert_eq!(doc["accessors"][0]["max"], json!([1., 3., 0.]));
    let positions = accessor(&doc, raw.bin, 0)?;
    assert_eq!(positions.count, 3);
    assert_eq!(positions.rows().next().unwrap()[..4], (-1f32).to_le_bytes());
    let typed: gltf_json::Root = serde_json::from_slice(raw.json)?;
    assert_eq!(typed.meshes.len(), 1);
    assert_eq!(typed.accessors.len(), 5);
    Ok(())
}

#[test]
fn optional_streams_can_be_absent_and_invalid_data_fails() -> Result<()> {
    let mut b = scene();
    b.meshes[0].primitives.push(Primitive {
        positions: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        ..Default::default()
    });
    let encoded = encode(&b)?;
    let (doc, _) = borrowed(&encoded)?;
    let p = &doc["meshes"][0]["primitives"][1];
    assert!(p.get("indices").is_none());
    assert_eq!(p["attributes"].as_object().unwrap().len(), 1);
    for mutate in [
        |s: &mut AssetBundle| s.meshes[0].primitives[0].indices[0] = 99,
        |s: &mut AssetBundle| s.meshes[0].primitives[0].material = Some(2),
        |s: &mut AssetBundle| s.meshes[0].primitives[0].positions[0][0] = f32::NAN,
        |s: &mut AssetBundle| s.nodes[0].id = "twin".into(),
        |s: &mut AssetBundle| s.nodes[1].parent = Some(0),
        |s: &mut AssetBundle| s.nodes[0].mesh = Some(1),
        |s: &mut AssetBundle| s.materials[0].metallic = 2.,
    ] {
        let mut bad = b.clone();
        mutate(&mut bad);
        assert!(encode(&bad).is_err());
    }
    Ok(())
}

#[test]
fn embedded_surface_is_lossless_and_validates_uv_bindings() -> Result<()> {
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
    use ronin_asset::pbr::{AlphaMode, Filter, Image, Sampler, Surface, TextureSlot, Wrap};
    let mut png = Vec::new();
    PngEncoder::new(&mut png).write_image(&[128, 128, 255, 255], 1, 1, ExtendedColorType::Rgba8)?;
    let slot = TextureSlot {
        image: Image {
            mime_type: "image/png".into(),
            bytes: png.clone().into(),
        },
        sampler: Sampler {
            wrap_s: Wrap::MirroredRepeat,
            wrap_t: Wrap::ClampToEdge,
            mag_filter: Some(Filter::Linear),
            min_filter: Some(Filter::Nearest),
            mip_filter: Some(Filter::Linear),
        },
        tex_coord: 1,
    };
    let mut b = scene();
    b.materials[0].surface = Surface {
        emissive: [0.25, 0., 0.5],
        alpha_mode: AlphaMode::Mask,
        alpha_cutoff: 0.25,
        double_sided: true,
        normal_scale: 0.5,
        occlusion_strength: 0.75,
        base_color_texture: Some(slot.clone()),
        normal_texture: Some(slot.clone()),
        emissive_texture: Some(slot.clone()),
        metallic_roughness_texture: Some(slot.clone()),
        occlusion_texture: Some(slot),
    };
    assert!(encode(&b).is_err());
    b.meshes[0].primitives[0]
        .extra_uvs
        .push(vec![[1., 0.], [0., 0.], [0.5, 0.5]]);
    let glb = encode(&b)?;
    let (doc, raw) = borrowed(&glb)?;
    let typed: gltf_json::Root = serde_json::from_slice(raw.json)?;
    assert_eq!(typed.images.len(), 1);
    assert_eq!(typed.textures.len(), 1);
    assert_eq!(typed.samplers.len(), 1);
    assert_eq!(
        doc["samplers"][0],
        json!({"wrapS":33648,"wrapT":33071,"magFilter":9729,"minFilter":9986})
    );
    let m = &doc["materials"][0];
    assert_eq!(m["alphaMode"], "MASK");
    assert_eq!(m["alphaCutoff"], 0.25);
    assert_eq!(m["normalTexture"]["scale"], 0.5);
    assert_eq!(m["occlusionTexture"]["strength"], 0.75);
    assert_eq!(m["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"], 1);
    let uv1 = doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(
        accessor(&doc, raw.bin, uv1)?.rows().next().unwrap()[..4],
        1f32.to_le_bytes()
    );
    let view = &doc["bufferViews"][doc["images"][0]["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap() as usize;
    let len = view["byteLength"].as_u64().unwrap() as usize;
    assert_eq!(raw.bin[start..start + len], png);
    Ok(())
}

fn rigged() -> AssetBundle {
    use ronin_asset::{Clip, Influences, Interpolation, Morph, Skin, Track, TrackValues};
    let mut nodes = Vec::new();
    for i in 0usize..8 {
        nodes.push(Node {
            id: format!("joint_{i}"),
            parent: i.checked_sub(1),
            translation: if i == 4 { [0., 0., 2.] } else { [0.; 3] },
            ..Default::default()
        });
    }
    nodes.push(Node {
        id: "character".into(),
        mesh: Some(0),
        skin: Some(0),
        weights: vec![0.],
        ..Default::default()
    });
    let mut inverse_bind_matrices = vec![glam::Mat4::IDENTITY.to_cols_array(); 8];
    inverse_bind_matrices[7][14] = 1.;
    let skin = Skin {
        id: "rig".into(),
        skeleton: Some(0),
        joints: (0..8).collect(),
        inverse_bind_matrices,
    };
    let primitive = Primitive {
        positions: vec![[1., 0., 0.], [0., 1., 0.], [0., 0., 0.]],
        morphs: vec![Morph {
            positions: vec![[1., 0., 0.], [0.; 3], [0.; 3]],
            ..Default::default()
        }],
        influences: vec![
            Influences {
                joints: vec![[0, 1, 2, 3]; 3],
                weights: vec![[0.125; 4]; 3],
            },
            Influences {
                joints: vec![[4, 5, 6, 7]; 3],
                weights: vec![[0.125; 4]; 3],
            },
        ],
        ..Default::default()
    };
    let c = std::f32::consts::FRAC_1_SQRT_2;
    let mut clip = Clip::rotation(
        "turn",
        0,
        vec![0., 2.],
        vec![[0., 0., 0., 1.], [0., 0., c, c]],
    );
    clip.tracks.push(Track {
        node: 8,
        times: vec![0., 2.],
        interpolation: Interpolation::CubicSpline,
        values: TrackValues::Weights(vec![
            vec![0.],
            vec![0.],
            vec![1.],
            vec![0.],
            vec![1.],
            vec![0.],
        ]),
    });
    AssetBundle {
        nodes,
        clips: vec![clip],
        skins: vec![skin],
        meshes: vec![Mesh {
            id: "body".into(),
            primitives: vec![primitive.clone(), primitive],
        }],
        ..Default::default()
    }
}

#[test]
fn rig_and_cubic_morph_export_every_influence_set() -> Result<()> {
    let b = rigged();
    let glb = encode(&b)?;
    let (doc, raw) = borrowed(&glb)?;
    let typed: gltf_json::Root = serde_json::from_slice(raw.json)?;
    assert_eq!(typed.animations.len(), 1);
    assert_eq!(typed.skins[0].joints.len(), 8);
    let keys = doc["animations"][0]["samplers"][1]["input"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(doc["accessors"][keys]["min"], json!([0.0]));
    assert_eq!(doc["accessors"][keys]["max"], json!([2.0]));
    assert_eq!(
        doc["animations"][0]["samplers"][1]["interpolation"],
        "CUBICSPLINE"
    );
    assert_eq!(doc["nodes"][8]["skin"], 0);
    let pose = b.sample(0, 1.)?;
    for index in 0..2 {
        let attrs = &doc["meshes"][0]["primitives"][index]["attributes"];
        let j = attrs["JOINTS_1"].as_u64().unwrap() as usize;
        let w = attrs["WEIGHTS_1"].as_u64().unwrap() as usize;
        assert_eq!(
            accessor(&doc, raw.bin, j)?.rows().next().unwrap(),
            [4, 0, 5, 0, 6, 0, 7, 0]
        );
        assert_eq!(accessor(&doc, raw.bin, w)?.count, 3);
        let [x, y, z] = b.deformed_positions(&pose, 8, index)?[0];
        // The cubic weight is 0.75, before a 45° rotation about +Z.
        // Four joints add 2 m and the last inverse bind contributes 1/8 m.
        let expected = 1.75 * std::f32::consts::FRAC_1_SQRT_2;
        assert!(
            (x - expected).abs() < 1e-5 && (y - expected).abs() < 1e-5 && (z - 1.125).abs() < 1e-5
        );
    }
    Ok(())
}

#[test]
fn rejects_dropped_or_invalid_influences_and_morphs() -> Result<()> {
    for mutate in [
        |b: &mut AssetBundle| b.meshes[0].primitives[0].influences.truncate(1),
        |b: &mut AssetBundle| b.meshes[0].primitives[0].influences[1].joints[0][2] = 8,
        |b: &mut AssetBundle| b.meshes[0].primitives[0].morphs.clear(),
        |b: &mut AssetBundle| b.meshes[0].primitives[0].morphs[0].positions.clear(),
        |b: &mut AssetBundle| b.skins[0].inverse_bind_matrices.truncate(1),
        |b: &mut AssetBundle| b.skins[0].joints[0] = 1,
        |b: &mut AssetBundle| b.skins[0].skeleton = Some(7),
        |b: &mut AssetBundle| b.nodes[8].weights.push(0.),
    ] {
        let mut b = rigged();
        mutate(&mut b);
        assert!(encode(&b).is_err());
    }
    let mut b = rigged();
    b.skins[0].inverse_bind_matrices.clear();
    let pose = b.sample(0, 1.)?;
    assert!((b.deformed_positions(&pose, 8, 0)?[0][2] - 1.).abs() < 1e-5);
    Ok(())
}
