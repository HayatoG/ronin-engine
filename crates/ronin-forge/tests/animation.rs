use anyhow::Result;
use glam::{Mat4, Quat, Vec3};
use ronin_asset::{Clip, Influences, Node};
use ronin_forge::{
    animation,
    model::{Builder, recipe},
};
use std::path::Path;

#[test]
fn open_about_own_pivot_without_drift() -> Result<()> {
    for (file, id, angle) in [
        ("chest/chest", "lid", -100f32),
        ("door/door", "gate", 90.),
        ("door/narrow", "gate", 90.),
    ] {
        let r = recipe(Path::new(&format!("../../examples/{file}.forge.json")))?;
        let b = Builder::default().build(&r)?;
        let idx = b.nodes.iter().position(|n| n.id == id).unwrap();
        let data = ronin_gltf::encode(&b)?;
        let (doc, raw) = ronin_gltf::borrowed(&data)?;
        for t in [0., 0.5, 1.] {
            let nodes = b.sample(0, t)?;
            let matrices = b.world_matrices(&nodes)?;
            let expected = if id == "lid" {
                Quat::from_rotation_x((t * angle).to_radians())
            } else {
                Quat::from_rotation_y((t * angle).to_radians())
            };
            assert!(Quat::from_array(nodes[idx].rotation).dot(expected).abs() > 0.999999);
            assert_eq!(nodes[idx].translation, b.nodes[idx].translation);
            let reference = ronin_verify::pose(&doc, raw.bin, Some(0), t)?;
            assert_eq!(reference.pivots[idx], nodes[idx].translation);
            let m = Mat4::from_cols_array(&matrices[idx]);
            let mesh = &b.meshes[nodes[idx].mesh.unwrap()];
            for (p, q) in mesh.primitives[0]
                .positions
                .iter()
                .zip(&reference.vertices[idx])
            {
                assert!(m.transform_point3((*p).into()).distance((*q).into()) < 1e-5);
            }
        }
    }
    Ok(())
}

#[test]
fn accessory_follows_joint_and_keeps_its_mesh() -> Result<()> {
    let mut b =
        Builder::default().build(&recipe(Path::new("../../examples/plate/plate.forge.json"))?)?;
    let i = b.nodes.iter().position(|n| n.id == "plate").unwrap();
    let accessory = b.nodes.iter().position(|n| n.id == "copy").unwrap();
    let mut rigid = b.meshes[0].clone();
    rigid.id = "charm".into();
    b.nodes[accessory].mesh = Some(b.meshes.len());
    b.meshes.push(rigid);
    let root = b.nodes.len();
    b.nodes.push(Node {
        id: "arm".into(),
        ..Default::default()
    });
    b.nodes.push(Node {
        id: "hand".into(),
        parent: Some(root),
        translation: [0., 1., 0.],
        ..Default::default()
    });
    for p in &mut b.meshes[b.nodes[i].mesh.unwrap()].primitives {
        p.influences = vec![Influences {
            joints: vec![[1, 0, 0, 0]; p.positions.len()],
            weights: vec![[1., 0., 0., 0.]; p.positions.len()],
        }];
    }
    b.clips.push(Clip::rotation(
        "turn",
        root + 1,
        vec![0., 1.],
        vec![
            Quat::IDENTITY.to_array(),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array(),
        ],
    ));
    let bound = animation::bind(&b, "plate", "armature", &["arm", "hand"])?;
    let attached = animation::attach(&bound, "copy", "hand", [0.1, 0., 0.])?;
    assert_eq!(attached.meshes, bound.meshes);
    let data = ronin_gltf::encode(&attached)?;
    let (doc, raw) = ronin_gltf::borrowed(&data)?;
    for t in [0., 0.5, 1.] {
        let pose = ronin_verify::pose(&doc, raw.bin, Some(0), t)?;
        let expected =
            Vec3::Y + Quat::from_rotation_y(t * std::f32::consts::FRAC_PI_2) * Vec3::X * 0.1;
        assert!(Vec3::from_array(pose.pivots[accessory]).distance(expected) < 1e-5);
    }
    Ok(())
}

#[test]
fn hero_tool_follows_animated_hand_without_moving_the_head_or_body() -> Result<()> {
    use serde_json::json;
    let hero = ronin_fixtures::generate()?.remove("hero.glb").unwrap();
    let (mut doc, raw) = ronin_gltf::borrowed(&hero)?;
    let original = doc.clone();
    let mut bin = raw.bin.to_vec();
    // Second fixture variant adds a third joint, sharing only the samples of
    // the head track. The spare shell becomes the hand-held rigid prop.
    doc["nodes"][0]["children"] = json!([1, 5]);
    doc["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Hand","translation":[0.5,1.,0.],"children":[4]}));
    doc["nodes"][4]["translation"] = json!([0.1, 0., 0.]);
    doc["scenes"][0]["nodes"] = json!([0, 2]);
    doc["animations"][0]["channels"]
        .as_array_mut()
        .unwrap()
        .push(json!({"sampler":0,"target":{"node":5,"path":"rotation"}}));
    doc["skins"][0]["joints"] = json!([0, 1, 5]);
    let accessor = doc["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize;
    let view = doc["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
    let old = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
    let start = bin.len();
    bin.extend_from_within(old..old + 128);
    bin.extend(
        Mat4::from_translation(Vec3::new(-0.5, -1., 0.))
            .to_cols_array()
            .into_iter()
            .flat_map(f32::to_le_bytes),
    );
    doc["bufferViews"][view]["byteOffset"] = json!(start);
    doc["bufferViews"][view]["byteLength"] = json!(192);
    doc["accessors"][accessor]["count"] = json!(3);
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    ronin_gltf::validate(&doc, &bin)?;
    for t in [0., 0.5, 1.] {
        let pose = ronin_verify::pose(&doc, &bin, Some(0), t)?;
        let reference = ronin_verify::pose(&original, raw.bin, Some(0), t)?;
        assert_eq!(&pose.vertices[..4], &reference.vertices[..4]);
        let expected = Vec3::new(0.5, 1., 0.)
            + Quat::from_rotation_y(t * std::f32::consts::FRAC_PI_2) * Vec3::X * 0.1;
        assert!(Vec3::from_array(pose.pivots[4]).distance(expected) < 1e-5);
    }
    Ok(())
}

#[test]
fn invalid_track_does_not_replace_open_clip() -> Result<()> {
    use serde_json::json;
    use std::fs;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("box.forge.json");
    let before = include_bytes!("../../../examples/chest/chest.forge.json");
    fs::write(&path, before)?;
    let key = recipe(&path)?.revision()?;
    let change = |id: &str| {
        json!({"schema_version":1,"expected_revision":key,"policy":"strict","operations":[
            {"op":"recipe.set_clip","id":"open","channels":[{"target":id,"times":[0.,2.],"values":{"rotation":[[0,0,0,1],[-0.5,0,0,0.8660254]]}}]}
        ]})
    };
    assert!(ronin_forge::recipe_edit::edit_recipe(&path, change("missing"), true).is_err());
    assert_eq!(fs::read(&path)?, before);
    let report = ronin_forge::recipe_edit::edit_recipe(&path, change("lid"), true)?;
    assert_eq!(report["changed"], json!(["clip/open"]));
    assert_eq!(
        Builder::default().build(&recipe(&path)?)?.clips[0].duration(),
        2.
    );
    Ok(())
}
