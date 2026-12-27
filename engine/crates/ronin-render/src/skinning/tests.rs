use super::*;
use ronin_asset::{Influences, Mesh, Morph, Skin};
use ronin_assets::{AssetSource, runtime::RuntimeSource};

#[test]
fn tolerance_is_euclidean_and_rejects_nan() {
    assert!(distance(Vec3::ZERO, Vec3::splat(0.6 * TOLERANCE_M), "test", 0).is_err());
    assert!(distance(Vec3::ZERO, Vec3::X * TOLERANCE_M, "test", 0).is_ok());
    assert!(distance(Vec3::ZERO, Vec3::NAN, "test", 0).is_err());
}

#[test]
#[ignore = "requires a compute adapter"]
fn hero_body_and_helmet_match_forge_and_rendered_corners() -> Result<()> {
    let hero = RuntimeSource {
        glb: include_bytes!("../../../../../examples/game/hero/model.glb"),
        manifest: include_bytes!("../../../../../examples/game/hero/model.ronin.json"),
    }
    .prepare("hero".into())?;
    let renderer = Renderer::offscreen()?;
    let report = verify(&renderer, &hero.bundle)?;
    assert_eq!(report["poses"], 4);
    assert_eq!(report["accessories"], json!(["Helmet"]));
    let samples = report["samples"].as_array().unwrap();
    for phase in ["rest", "start", "middle", "end"] {
        assert!(
            samples
                .iter()
                .any(|s| s["phase"] == phase && s["node"] == "Body" && s["morphs"] == 1)
        );
        assert!(
            samples.iter().any(|s| s["phase"] == phase
                && s["node"] == "Helmet"
                && s["attached_to"] == "Head")
        );
    }
    println!(
        "{} / {}: {} vertices, max error {} m",
        report["backend"], report["device"], report["vertices"], report["max_error_m"]
    );
    Ok(())
}

#[test]
#[ignore = "requires a compute adapter"]
fn four_weights_second_stream_and_morph_only_share_one_dispatch() -> Result<()> {
    let mut bundle = AssetBundle::default();
    for i in 0..5 {
        bundle.nodes.push(Node {
            id: format!("joint{i}"),
            parent: if i == 0 { None } else { Some(0) },
            translation: [0., i as f32, 0.],
            ..Default::default()
        });
    }
    bundle.skins.push(Skin {
        id: "armature".into(),
        joints: (0..5).collect(),
        inverse_bind_matrices: (0..5)
            .map(|i| Mat4::from_translation(Vec3::NEG_Y * i as f32).to_cols_array())
            .collect(),
        skeleton: Some(0),
    });
    let face = Primitive {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        morphs: vec![Morph {
            positions: vec![[0.1, 0., 0.]; 3],
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut skin = face.clone();
    skin.influences = vec![
        Influences {
            joints: vec![[0, 1, 2, 3]; 3],
            weights: vec![[0.1, 0.2, 0.3, 0.1]; 3],
        },
        Influences {
            joints: vec![[4, 0, 0, 0]; 3],
            weights: vec![[0.3, 0., 0., 0.]; 3],
        },
    ];
    for (i, p) in [skin, face].into_iter().enumerate() {
        bundle.meshes.push(Mesh {
            id: format!("mesh{i}"),
            primitives: vec![p],
        });
        bundle.nodes.push(Node {
            id: format!("body{i}"),
            mesh: Some(i),
            skin: (i == 0).then_some(0),
            weights: vec![0.5],
            translation: [0., 0.5, 0.],
            ..Default::default()
        });
    }
    for index in [3, 4] {
        bundle.clips.push(ronin_asset::Clip::rotation(
            &format!("bend{index}"),
            index,
            vec![0., 1.5],
            vec![
                glam::Quat::IDENTITY.to_array(),
                glam::Quat::from_rotation_z(1.).to_array(),
            ],
        ));
    }
    let report = verify(&Renderer::offscreen()?, &bundle)?;
    assert_eq!(report["poses"], 7);
    assert_eq!(report["vertices"], 42);
    assert_eq!(report["samples"][0]["weight_sets"], 2);
    assert_eq!(report["samples"][1]["weight_sets"], 0);
    Ok(())
}
