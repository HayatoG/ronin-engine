use anyhow::Result;
use ronin_forge::bake::{BakeProfile, bake, collision, publish};
use serde_json::{Value, json};
use std::{fs, path::Path};
const CHEST: &str = "../../examples/chest/chest.forge.json";

#[test]
fn t14_sweep_requires_open_door_and_vertical_clearance() -> Result<()> {
    for (name, width, passes) in [("door", 0.90, true), ("narrow", 0.65, false)] {
        let file = format!("../../examples/door/{name}.forge.json");
        let b = bake(Path::new(&file), &BakeProfile::named("game-static")?)?;
        let sweep = collision::corridor(&b, 0.35, 1.8, 0.02)?;
        assert_eq!(sweep["passes"], passes, "{sweep}");
        assert!(
            (sweep["clear_width_m"].as_f64().unwrap() - width).abs() < 0.001,
            "{sweep}"
        );
        assert!((sweep["required_width_m"].as_f64().unwrap() - 0.74).abs() < 0.001);
        assert_eq!(collision::corridor(&b, 0.35, 2.6, 0.02)?["passes"], false);
        assert_eq!(b.clips[0].id, "open");
    }
    Ok(())
}

#[test]
fn references_resolve_and_corruption_is_fatal() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("game");
    let profile = BakeProfile::named("game-static")?;
    let file = Path::new(CHEST);
    publish(file, &profile, &out)?;
    let mut glb = fs::read(out.join("model.glb"))?;
    let manifest = fs::read(out.join("model.ronin.json"))?;
    let b = ronin_asset_io::load(&glb, &manifest)?;
    assert_eq!(b, bake(file, &profile)?);
    assert!(b.nodes.len() > b.meshes.len());
    assert_eq!(b.lods.len(), 3 * b.meshes.len());
    assert_eq!(
        b.colliders.len(),
        b.nodes.iter().filter(|n| n.mesh.is_some()).count()
    );
    assert_eq!(
        ronin_gltf::borrowed(&glb)?.0["meshes"]
            .as_array()
            .unwrap()
            .len(),
        b.meshes.len()
    );
    for l in &b.lods {
        assert_eq!(l.triangles, b.level_mesh(l.mesh, l.level)?.triangles());
    }
    for k in ["revision", "version", "nodes", "colliders", "lods"] {
        let mut doc: Value = serde_json::from_slice(&manifest)?;
        doc[k] = match k {
            "version" => json!(2),
            "revision" => json!("invalid"),
            "nodes" => json!({"lid":2000}),
            _ => json!([]),
        };
        assert!(ronin_asset_io::load(&glb, &serde_json::to_vec(&doc)?).is_err());
    }
    let i = glb.len() - 4;
    glb[i] ^= 1;
    assert!(ronin_asset_io::load(&glb, &manifest).is_err());
    assert!(publish(file, &profile, &out).is_err());
    assert_eq!(fs::read(out.join("model.ronin.json"))?, manifest);
    Ok(())
}

#[test]
fn game_character_is_lossless_and_profile_limits_are_enforced() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("hero.glb");
    let raw = ronin_fixtures::generate()?.remove("hero.glb").unwrap();
    fs::write(&file, &raw)?;
    let out = temp.path().join("game");
    let mut profile = BakeProfile::named("game-static")?;
    assert!(publish(&file, &profile, &out).is_err());
    profile.max_triangles = 2;
    assert!(publish(Path::new(CHEST), &profile, &out).is_err());
    let mut profile = BakeProfile::named("game-character")?;
    profile.max_influences = 1;
    assert!(publish(&file, &profile, &out).is_err());
    profile.max_influences = 8;
    profile.max_image_dimension = 1;
    assert!(publish(&file, &profile, &out).is_err());
    assert!(!out.exists());
    profile.max_image_dimension = 4096;
    publish(&file, &profile, &out)?;
    let model = ronin_asset_io::load(
        &fs::read(out.join("model.glb"))?,
        &fs::read(out.join("model.ronin.json"))?,
    )?;
    let original = ronin_asset_io::decode(&raw)?;
    assert_eq!(model.meshes, original.meshes);
    assert_eq!(model.skins, original.skins);
    assert_eq!(model.clips, original.clips);
    assert_eq!(model.materials, original.materials);
    assert!(
        model
            .lods
            .iter()
            .filter(|l| l.mesh == 0)
            .all(|l| l.geometry.is_none())
    );
    Ok(())
}

#[test]
fn reduced_geometry_round_trips_without_a_second_visible_mesh() -> Result<()> {
    use ronin_asset::{AssetBundle, Mesh, Node, Primitive};
    let source = AssetBundle {
        revision: "rev_panel".into(),
        nodes: vec![Node {
            id: "panel".into(),
            mesh: Some(0),
            ..Default::default()
        }],
        meshes: vec![Mesh {
            id: "panel".into(),
            primitives: vec![Primitive {
                positions: vec![
                    [0., 0., 0.],
                    [2., 0., 0.],
                    [2., 2., 0.],
                    [0., 2., 0.],
                    [1., 1., 0.],
                ],
                indices: vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4],
                ..Default::default()
            }],
        }],
        ..Default::default()
    };
    let mut profile = BakeProfile::named("game-static")?;
    profile.ratios = vec![1., 0.5];
    profile.collider = "sphere".into();
    let (bundle, _) = ronin_forge::bake::prepare(source, &profile)?;
    let glb = ronin_gltf::encode(&bundle)?;
    let sidecar = ronin_asset_io::encode_manifest(&bundle, &profile.name, &glb)?;
    let loaded = ronin_asset_io::load(&glb, &sidecar)?;
    assert_eq!(loaded, bundle);
    assert_eq!(loaded.meshes.len(), 1);
    assert_eq!(loaded.level_mesh(0, 0)?.triangles(), 4);
    assert_eq!(loaded.level_mesh(0, 1)?.triangles(), 2);
    Ok(())
}

#[test]
fn bind_a_character_from_the_editable_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("hero.glb");
    let doc = dir.path().join("hero.forge.json");
    fs::write(&src, &ronin_fixtures::generate()?["hero.glb"])?;
    let original = ronin_forge::import(&src, &doc)?;
    let edit = serde_json::from_slice(include_bytes!("../../../examples/helmet/scale.json"))?;
    let applied = ronin_forge::agent_edit(&doc, edit, true)?;
    assert_ne!(applied["revision"], original["revision"]);
    let p = BakeProfile::named("game-character")?;
    let b = bake(&doc, &p)?;
    assert_eq!(b.revision, applied["revision"]);
    assert_ne!(b.nodes[3].scale, b.nodes[4].scale);
    assert_eq!(b.nodes[3].mesh, b.nodes[4].mesh);
    assert_eq!(b.clips.len(), 1);
    let restored = ronin_asset_io::decode(&fs::read(src)?)?;
    assert_eq!(b.meshes, restored.meshes);
    Ok(())
}
