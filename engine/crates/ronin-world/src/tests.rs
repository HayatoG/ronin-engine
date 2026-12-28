use super::*;
use Command::*;

fn spawn(name: &str, parent: Option<&str>) -> Command {
    Command::Spawn(super::Spawn {
        id: name.into(),
        parent: parent.map(EntityId::from),
        transform: Transform::default(),
        components: BTreeMap::new(),
    })
}

fn movement(x: f32) -> Transform {
    Transform {
        translation: [x, 0., 0.],
        ..Default::default()
    }
}

#[test]
fn ordered_dirty_subtrees_and_local_global_conversion() -> Result<()> {
    let mut w = World::default();
    w.queue(spawn("a", Some("b")));
    w.queue(spawn("b", Some("z")));
    w.queue(spawn("z", None));
    w.queue(spawn("other", None));
    let parent = Transform {
        translation: [4., 5., 6.],
        scale: [-2., 3., 1.],
        rotation_xyzw: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array(),
    };
    w.queue(SetTransform("z".into(), parent));
    let local = Transform {
        rotation_xyzw: Quat::from_rotation_z(0.48).to_array(),
        ..movement(1.)
    };
    w.queue(SetTransform("b".into(), local));
    assert!(w.is_empty());
    w.flush()?;
    let id = EntityId::from("a");
    let matrix = w.global(&id)?;
    assert!(matrix.determinant() < 0.);
    let point = Vec3::new(0.4, 0.2, 0.1);
    let expected = parent
        .matrix()?
        .transform_point3(local.matrix()?.transform_point3(point));
    let world = w.local_to_world(&id, point)?;
    assert!(world.abs_diff_eq(expected, 1e-5));
    assert!(w.world_to_local(&id, world)?.abs_diff_eq(point, 1e-5));
    w.queue(SetTransform("b".into(), movement(2.)));
    w.queue(SetTransform("b".into(), movement(3.)));
    w.flush()?;
    assert_eq!(w.updated(), &[EntityId::from("b"), id.clone()]);
    assert!(
        w.local_to_world(&id, Vec3::ZERO)?
            .abs_diff_eq(Vec3::new(4., 5., 12.), 1e-5)
    );
    w.queue(SetTransform("b".into(), movement(3.)));
    w.flush()?;
    assert!(w.updated().is_empty());
    w.queue(Reparent("b".into(), Some("other".into())));
    w.flush()?;
    assert_eq!(w.updated(), &[EntityId::from("b"), id.clone()]);
    assert_eq!(w.local_to_world(&id, Vec3::ZERO)?, Vec3::new(3., 0., 0.));
    w.queue(SetTransform("z".into(), movement(0.)));
    w.flush()?;
    assert_eq!(w.updated(), &[EntityId::from("z")]);
    Ok(())
}

#[test]
fn bad_batch_discards_all_edits_and_no_pending_reference_survives() -> Result<()> {
    let mut w = World::default();
    w.queue(spawn("main", None));
    w.queue(spawn("leaf", Some("main")));
    w.queue(spawn("key", None));
    w.queue(SetComponent(
        "leaf".into(),
        "Interaction".into(),
        json!({"action":"open","target":"key"}),
    ));
    w.flush()?;
    let before = w.snapshot();
    for command in [
        Reparent("main".into(), Some("leaf".into())),
        Despawn("main".into()),
        Despawn("key".into()),
        spawn("main", None),
        spawn(" ", None),
        spawn("child", Some("absent")),
        SetTransform("main".into(), movement(f32::NAN)),
        SetTransform(
            "main".into(),
            Transform {
                scale: [0., 1., 1.],
                ..Default::default()
            },
        ),
        SetComponent("leaf".into(), "Internal".into(), json!({})),
        SetComponent("leaf".into(), "Parent".into(), json!({"entity":"main"})),
        SetComponent(
            "leaf".into(),
            "Interaction".into(),
            json!({"action":"open","range_m":-1}),
        ),
        SetComponent(
            "leaf".into(),
            "Interaction".into(),
            json!({"action":"open","typo":true}),
        ),
    ] {
        w.queue(SetTransform("leaf".into(), movement(9.)));
        w.queue(command);
        assert!(w.flush().is_err());
        assert_eq!(before, w.snapshot());
        assert_eq!(w.global(&"leaf".into())?, Mat4::IDENTITY);
        w.flush()?;
        assert!(w.updated().is_empty());
    }
    assert_eq!(w.query("Interaction")?, [EntityId::from("leaf")]);
    assert_eq!(w.component(&"leaf".into(), "Interaction")?["range_m"], 1.5);
    w.queue(Despawn("main".into()));
    w.queue(Despawn("key".into()));
    w.queue(RemoveComponent("leaf".into(), "Interaction".into()));
    w.queue(Reparent("leaf".into(), None));
    w.flush()?;
    assert_eq!(w.len(), 1);
    assert!(w.query("Interaction")?.is_empty());
    assert!(w.query("Parent")?.is_empty());
    assert!(w.incoming.is_empty());
    assert!(w.children.is_empty());
    Ok(())
}

#[test]
fn snapshot_has_canonical_order_and_omits_visual_only_state_from_digest() -> Result<()> {
    let mut a = World::default();
    let mut b = World::default();
    for id in ["a", "c", "b"] {
        a.queue(spawn(id, None));
    }
    for id in ["c", "a", "b"] {
        b.queue(spawn(id, None));
    }
    b.queue(SetTransform(
        "a".into(),
        Transform {
            rotation_xyzw: [0., -0., 0., -1.],
            ..movement(-0.)
        },
    ));
    a.flush()?;
    b.flush()?;
    assert_eq!(
        serde_json::to_vec(&a.snapshot())?,
        serde_json::to_vec(&b.snapshot())?
    );
    assert_eq!(
        a.query("Transform")?,
        [EntityId::from("a"), "b".into(), "c".into()]
    );
    a.queue(spawn("eye", None));
    a.queue(SetComponent(
        "eye".into(),
        "Camera".into(),
        json!({"follow":"a"}),
    ));
    a.queue(SetTransform("eye".into(), movement(10.)));
    a.flush()?;
    assert_ne!(a.snapshot(), b.snapshot());
    assert_eq!(a.authoritative(), b.authoritative());
    a.queue(Reparent("b".into(), Some("eye".into())));
    a.flush()?;
    assert_eq!(a.authoritative()["entities"].as_array().unwrap().len(), 4);
    assert_eq!(a.registry().as_object().unwrap().len(), 15);
    Ok(())
}

#[test]
fn fork_keeps_work_deferred_and_storage_independent() -> Result<()> {
    let mut world = World::default();
    world.queue(spawn("root", None));
    world.flush()?;
    world.queue(SetTransform("root".into(), movement(3.)));
    let mut fork = world.fork()?;
    assert_eq!(world.snapshot(), fork.snapshot());
    fork.flush()?;
    assert_ne!(world.snapshot(), fork.snapshot());
    world.flush()?;
    assert_eq!(world.snapshot(), fork.snapshot());
    fork.queue(Despawn("root".into()));
    fork.flush()?;
    assert_eq!(world.len(), 1);
    assert!(fork.is_empty());
    Ok(())
}

#[test]
fn rejects_overflow_and_excessive_depth_before_publishing() {
    let mut w = World::default();
    for i in 0..257 {
        let parent = (i > 0).then(|| (i - 1).to_string());
        w.queue(spawn(&i.to_string(), parent.as_deref()));
    }
    assert!(w.flush().unwrap_err().to_string().contains("E_LIMIT"));
    assert!(w.is_empty());
    w.queue(spawn("root", None));
    w.queue(spawn("child", Some("root")));
    w.queue(SetTransform("root".into(), movement(f32::MAX)));
    w.queue(SetTransform("child".into(), movement(f32::MAX)));
    assert!(w.flush().unwrap_err().to_string().contains("E_TRANSFORM"));
    assert!(w.is_empty());
}

#[test]
fn digest_cache_tracks_only_committed_mutations() -> anyhow::Result<()> {
    let mut world = World::default();
    let verify = |world: &World| -> anyhow::Result<String> {
        let h = world.digest_with("frozen")?;
        assert_eq!(h, ronin_core::digest(&(world.authoritative(), "frozen"))?);
        Ok(h)
    };
    let first = verify(&world)?;
    world.queue(spawn("watched", None));
    assert_eq!(verify(&world)?, first);
    world.flush()?;
    let spawned = verify(&world)?;
    assert_ne!(spawned, first);
    world.queue(Command::SetTransform(
        "watched".into(),
        Transform {
            translation: [5., 0., 0.],
            ..Default::default()
        },
    ));
    let fork = world.fork()?;
    world.flush()?;
    let moved = verify(&world)?;
    assert_ne!(spawned, moved);
    assert_eq!(verify(&fork)?, spawned);
    world.queue(Command::SetTransform(
        "missing".into(),
        Transform::default(),
    ));
    assert!(world.flush().is_err());
    assert_eq!(verify(&world)?, moved);
    world.flush()?;
    assert_eq!(verify(&world)?, moved);
    Ok(())
}

#[test]
fn machines_migrate_by_version_and_reject_ambiguous_or_unknown_payloads() -> Result<()> {
    let mut world = World::default();
    world.queue(spawn("watcher", None));
    let set = |data| SetComponent("watcher".into(), "StateMachine".into(), data);
    world.queue(set(json!({"version":0,"mode":"alert","listen":"alarm"})));
    world.flush()?;
    assert_eq!(
        world.component(&"watcher".into(), "StateMachine")?,
        &json!({"version":1,"state":"alert","listen":"alarm","pending":null,"owned":false})
    );
    let before = world.snapshot();
    for bad in [
        json!({"version":2}),
        json!({"version":0,"mode":"a","state":"b"}),
        json!({"state":"bad id"}),
    ] {
        world.queue(set(bad));
        assert!(world.flush().is_err());
        assert_eq!(world.snapshot(), before);
    }
    Ok(())
}
