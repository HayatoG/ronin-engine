use super::*;
use ronin_asset::Primitive;
use ronin_core::InputFrame;
use std::path::Path;

fn courtyard() -> Result<Game> {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    Game::open(&project, "courtyard", 48291)
}

fn camera(back: bool) -> Camera {
    let eye = Vec3::new(0., 2., 18.);
    let target = eye + if back { Vec3::Z } else { Vec3::NEG_Z };
    let lens = if back {
        Mat4::perspective_rh(1., 1., 0.1, 100.)
    } else {
        Mat4::orthographic_rh(-12., 12., -10., 10., 0.1, 100.)
    };
    Camera {
        eye,
        target,
        view_proj: lens * Mat4::look_at_rh(eye, target, Vec3::Y),
        orthographic: !back,
    }
}

fn number(frame: &Frame, name: &str) -> u32 {
    *frame.ids.iter().find(|(_, id)| *id == name).unwrap().0
}

fn contains(frame: &Frame, name: &str, expected: Mat4) -> bool {
    frame
        .batches
        .iter()
        .flat_map(|b| &b.instances)
        .any(|i| i.id == number(frame, name) && i.model.abs_diff_eq(expected, 1e-5))
}

#[test]
fn culls_behind_camera_batches_repeated_parts_and_keeps_entity_ids() -> Result<()> {
    let mut game = courtyard()?;
    let mut extractor = Extractor::default();
    let before = game.snapshot();
    let frame = extractor.extract(&game, camera(false))?;
    let hidden = extractor.extract(&game, camera(true))?;
    assert_eq!(game.snapshot(), before);
    assert!(!frame.ids.contains_key(&0));
    assert_eq!(frame.ids.len(), game.world().query("Renderable")?.len());
    assert_eq!(frame.culled, 0);
    assert_eq!(hidden.ids, frame.ids);
    assert!(hidden.batches.is_empty());
    let visible: usize = frame.batches.iter().map(|b| b.instances.len()).sum();
    assert_eq!(visible, hidden.culled);
    assert!(visible > 300 && frame.batches.len() < visible / 2);
    let left = number(&frame, "wall_left");
    let right = number(&frame, "wall_right");
    assert!(
        frame
            .batches
            .iter()
            .any(|b| b.instances.iter().any(|i| i.id == left)
                && b.instances.iter().any(|i| i.id == right))
    );
    assert!(frame.light_color.x > frame.light_color.z && frame.sun.y > 0.);
    let mut input = InputFrame {
        movement: [0., 1.],
        ..Default::default()
    };
    for _ in 0..20 {
        game.step(&input)?;
    }
    input.held.insert("interact".into());
    game.step(&input)?;
    let after = extractor.extract(&game, camera(false))?;
    assert_eq!(after.tick, 21);
    assert!(!after.ids.contains_key(&number(&frame, "key")));
    assert_eq!(number(&after, "player"), number(&frame, "player"));
    assert_eq!(
        after.ids,
        Extractor::default().extract(&game, camera(false))?.ids
    );
    Ok(())
}

#[test]
fn opening_rotates_real_pivots_without_rebuilding_buffers() -> Result<()> {
    let mut game = courtyard()?;
    let mut extractor = Extractor::default();
    // Keep the skinned player's locomotion pose identical in both samples.
    // Only the two rigid clips change between the closed and half-open frames.
    for _ in 0..30 {
        game.step(&Default::default())?;
    }
    let frame = extractor.extract(&game, camera(false))?;
    for id in ["gate_frame", "reward_chest"] {
        game.state.clips.insert(id.into(), ("open".into(), 0));
    }
    let half = extractor.extract(&game, camera(false))?;
    assert_eq!(frame.batches.len(), half.batches.len());
    for (a, b) in frame.batches.iter().zip(&half.batches) {
        assert!(Arc::ptr_eq(&a.geometry, &b.geometry));
        assert!(Arc::ptr_eq(&a.material, &b.material));
    }
    let hinge = Mat4::from_translation(Vec3::new(-0.45, 0., 0.));
    let lid = Mat4::from_translation(Vec3::new(0., 0.52, -6.34));
    assert!(contains(&frame, "gate_frame", hinge));
    assert!(contains(&frame, "reward_chest", lid));
    assert!(contains(
        &half,
        "gate_frame",
        hinge * Mat4::from_rotation_y(45_f32.to_radians())
    ));
    assert!(contains(
        &half,
        "reward_chest",
        lid * Mat4::from_rotation_x(-50_f32.to_radians())
    ));
    Ok(())
}

#[test]
fn isolated_material_edit_retains_geometry_and_previous_frame() -> Result<()> {
    let mut game = courtyard()?;
    let mut extractor = Extractor::default();
    let old = extractor.extract(&game, camera(false))?;
    let wall = game.project.assets.get_mut("wall").unwrap();
    for material in &mut Arc::make_mut(&mut wall.bundle).materials {
        material.base_color = [0., 0.1, 0.2, 0.5];
        material.surface.alpha_mode = AlphaMode::Auto;
    }
    let current = extractor.extract(&game, camera(false))?;
    let mut count = 0;
    for (before, after) in old.batches.iter().zip(&current.batches) {
        assert!(Arc::ptr_eq(&before.geometry, &after.geometry));
        if before
            .instances
            .iter()
            .any(|i| i.id == number(&old, "wall_left"))
        {
            assert_eq!(after.material.base_color, [0., 0.1, 0.2, 0.5]);
            assert_eq!(after.material.surface.alpha_mode, AlphaMode::Blend);
            assert_ne!(before.material.base_color, after.material.base_color);
            count += 1;
        }
    }
    assert!(count > 0);
    Ok(())
}

#[test]
fn skin_and_morph_use_the_asset_pose_without_losing_texture_mapping() -> Result<()> {
    let mut game = courtyard()?;
    let mut world = game.world().fork()?;
    for (name, component) in [
        ("Renderable", serde_json::json!({"asset":"hero"})),
        (
            "Animator",
            serde_json::json!({"clip":"turn","autoplay":false}),
        ),
    ] {
        world.queue(ronin_world::Command::SetComponent(
            "player".into(),
            name.into(),
            component,
        ));
    }
    game.sim = ronin_game::Simulation::from_world(game.seed, world)?;
    let bundle = &game.project.assets["hero"].bundle;
    let node = bundle.nodes.iter().position(|n| n.id == "Body").unwrap();
    let primitive = &bundle.meshes[bundle.nodes[node].mesh.unwrap()].primitives[0];
    let nodes = bundle.sample(0, 0.5)?;
    let matrices = bundle.world_matrices(&nodes)?;
    let pose = geometry::Deform {
        bundle,
        nodes: &nodes,
        matrices: &matrices,
        node,
        primitive: 0,
    };
    let geometry = geometry::build(primitive, 0, Some(pose))?;
    let positions = bundle.deformed_positions(&nodes, node, 0)?;
    for (&submitted, &source) in geometry.indices.iter().zip(&primitive.indices) {
        let vertex = geometry.vertices[submitted as usize];
        assert_eq!(vertex.position, positions[source as usize]);
        assert_eq!(vertex.uv, primitive.uvs[source as usize]);
    }
    let frame = Extractor::default().extract(&game, camera(false))?;
    let body = frame
        .batches
        .iter()
        .find(|batch| {
            batch.geometry.indices.len() == primitive.indices.len()
                && batch
                    .instances
                    .iter()
                    .any(|i| i.id == number(&frame, "player"))
        })
        .unwrap();
    assert_ne!(body.geometry.key, geometry.key);
    assert_eq!(
        body.material.surface.base_color_texture,
        bundle.materials[0].surface.base_color_texture
    );
    assert!(body.material.surface.base_color_texture.is_some());
    Ok(())
}

#[test]
fn generates_indexed_frames_for_mirrored_uvs_and_respects_wgpu_near_plane() -> Result<()> {
    let primitive = Primitive {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        uvs: vec![[0., 0.], [1., 0.], [0., 1.]],
        extra_uvs: vec![vec![[0., 0.], [1., 0.], [0., -1.]]],
        ..Default::default()
    };
    let front = geometry::build(&primitive, 0, None)?;
    let flipped = geometry::build(&primitive, 1, None)?;
    assert_eq!(front.indices, [0, 1, 2]);
    assert_ne!(front.key, flipped.key);
    for vertex in front.vertices {
        assert_eq!(vertex.normal, [0., 0., 1.]);
        assert_eq!(vertex.tangent, [1., 0., 0., 1.]);
    }
    assert_eq!(flipped.vertices[0].tangent, [1., 0., 0., -1.]);
    let bounds = geometry::bounds(&flipped);
    assert!(!outside(Mat4::IDENTITY, bounds));
    assert!(outside(Mat4::from_translation(Vec3::NEG_Z * 0.1), bounds));
    assert!(outside(Mat4::from_translation(Vec3::Z * 1.01), bounds));
    Ok(())
}
