use anyhow::Result;
use ronin_physics::{BodyKind, BoxBody, DT, Layers, MARGIN, Physics, RADIUS};
const I: [f32; 4] = [0., 0., 0., 1.];

fn floor() -> Result<Physics> {
    let mut p = Physics::default();
    p.add_box("floor", [0., -0.1, 0.], [30., 0.1, 30.], I, false)?;
    Ok(p)
}

#[test]
fn fast_capsule_and_dynamic_ccd_cannot_tunnel_through_thin_wall() -> Result<()> {
    let mut p = floor()?;
    p.add_box(
        "gate_frame/gate_board#1",
        [0., 1., 0.],
        [5., 1., 0.005],
        I,
        false,
    )?;
    let feet = [0., 0., 4.];
    let delta = [0., 0., -10.];
    let hit = p.sweep_capsule(feet, delta, Layers::default())?.unwrap();
    assert_eq!(hit.id, "gate_frame/gate_board#1");
    assert!(
        (hit.distance - (4. - RADIUS - MARGIN - 0.005)).abs() < 0.002,
        "{hit:?}"
    );
    let motion = p.walk(feet, delta)?;
    assert!(motion.feet[2] >= RADIUS + MARGIN, "{motion:?}");
    assert!(motion.contacts.contains(&hit.id));
    p.insert_box(
        "bullet",
        BoxBody {
            kind: BodyKind::Dynamic,
            center: [0., 1., 2.],
            half: [0.05; 3],
            ..Default::default()
        },
    )?;
    p.set_velocity("bullet", [0., 0., -300.])?;
    p.step()?;
    assert!(p.body_pose("bullet")?.center[2] > 0.);
    Ok(())
}

#[test]
fn margin_rejects_narrow_door_and_allows_wide_door() -> Result<()> {
    for gap in [0.65, 0.72, 0.73, 0.75, 0.90] {
        let mut p = floor()?;
        for (side, id) in [(-1., "left"), (1., "right")] {
            p.add_box(
                id,
                [side * (gap * 0.5 + 0.5), 1.2, 0.],
                [0.5, 1.2, 0.16],
                I,
                false,
            )?;
        }
        let mut feet = [0., 0., 1.5];
        let mut contacts = vec![];
        for _ in 0..70 {
            p.step()?;
            let motion = p.walk(feet, [0., 0., -3. * DT])?;
            feet = motion.feet;
            contacts = motion.contacts;
        }
        if gap < 2. * (RADIUS + MARGIN) {
            assert!(
                feet[2] > 0.16 && contacts.iter().any(|s| s == "left" || s == "right"),
                "{gap} {feet:?} {contacts:?}"
            );
        } else {
            assert!(feet[2] < -1.9, "{feet:?}");
        }
    }
    Ok(())
}

#[test]
fn gravity_resolves_floor_and_keeps_ordered_contacts() -> Result<()> {
    let mut p = floor()?;
    let mut feet = [0., 2., 0.];
    p.insert_box(
        "crate",
        BoxBody {
            center: [3., 2., 0.],
            kind: BodyKind::Dynamic,
            ..Default::default()
        },
    )?;
    for tick in 0..150 {
        p.step()?;
        let motion = p.walk(feet, [0.; 3])?;
        feet = motion.feet;
        if tick > 100 {
            assert!(feet[1].abs() < 0.002 && motion.grounded, "{motion:?}");
            assert_eq!(motion.contacts, ["floor"]);
            assert_eq!(motion.vertical_velocity, 0.);
            assert_eq!(p.contacts(), [["crate", "floor"]]);
        }
    }
    assert!((p.body_pose("crate")?.center[1] - 0.5).abs() < 0.01);
    assert_eq!(p.ticks(), 150);
    Ok(())
}

#[test]
fn stairs_and_slopes_obey_climb_limits() -> Result<()> {
    for (height, passes) in [(0.17, true), (0.48, false)] {
        let mut p = floor()?;
        p.add_box(
            "stair",
            [0., height * 0.5, -1.],
            [2., height * 0.5, 1.],
            I,
            false,
        )?;
        let mut feet = [0., 0., 1.];
        for _ in 0..35 {
            p.step()?;
            feet = p.walk(feet, [0., 0., -3. * DT])?.feet;
        }
        assert_eq!(feet[2] < 0., passes, "stair {height} {feet:?}");
        if passes {
            assert!((feet[1] - height).abs() < 0.004, "{feet:?}");
        }
    }
    for (angle, passes) in [(25_f32, true), (65., false)] {
        let mut p = floor()?;
        let q = glam::Quat::from_rotation_x(angle.to_radians());
        let center = q * glam::Vec3::new(0., -0.05, -1.);
        p.add_box(
            "slope",
            center.to_array(),
            [2., 0.05, 1.],
            q.to_array(),
            false,
        )?;
        let mut feet = [0., 0., 1.];
        for _ in 0..40 {
            p.step()?;
            feet = p.walk(feet, [0., 0., -3. * DT])?.feet;
        }
        assert_eq!(
            feet[2] < -0.3 && feet[1] > 0.15,
            passes,
            "slope {angle} {feet:?}"
        );
    }
    Ok(())
}

#[test]
fn ray_ids_sensors_and_layers_obey_pose_authority() -> Result<()> {
    let mut p = floor()?;
    let id = "gate_frame/gate_board#1";
    let from = [0., 0.8, 2.];
    let to = [0., 0.8, -2.];
    p.add_box(id, [0., 1., 0.], [0.5, 1., 0.1], I, true)?;
    p.insert_box(
        "trigger",
        BoxBody {
            sensor: true,
            center: [0., 0.9, 1.],
            ..Default::default()
        },
    )?;
    assert_eq!(p.ray(from, to)?.as_deref(), Some(id));
    assert_eq!(p.walk([0., 0., 1.], [0.; 3])?.sensors, ["trigger"]);
    assert!(p.set_box("floor", [0.; 3], I).is_err());
    p.set_box(id, [4., 1., 0.], I)?;
    assert_eq!(p.ray(from, to)?.as_deref(), Some(id));
    p.step()?;
    assert!(p.ray(from, to)?.is_none());
    p.insert_box(
        "mask",
        BoxBody {
            layers: Layers {
                membership: 2,
                mask: 2,
            },
            center: [0., 1., 0.],
            ..Default::default()
        },
    )?;
    assert!(
        p.ray_filtered(
            from,
            to,
            Layers {
                membership: 1,
                mask: 1
            }
        )?
        .is_none()
    );
    assert_eq!(
        p.ray_filtered(
            from,
            to,
            Layers {
                membership: 2,
                mask: 2
            }
        )?
        .unwrap()
        .id,
        "mask"
    );
    p.remove("mask")?;
    assert!(p.ray(from, to)?.is_none());
    assert!(p.ray([f32::NAN; 3], to).is_err());
    assert!(p.set_box(id, [1.; 3], [0.; 4]).is_err());
    assert!(p.add_box(id, [0.; 3], [1.; 3], I, false).is_err());
    p.insert_box(
        "token",
        BoxBody {
            center: [0., 0.9, 1.],
            kind: BodyKind::Dynamic,
            half: [0.05; 3],
            ..Default::default()
        },
    )?;
    p.step()?;
    assert!(p.overlaps().contains(&["token".into(), "trigger".into()]));
    Ok(())
}

#[test]
fn courtyard_walk_progresses_each_tick() -> Result<()> {
    let mut p = Physics::default();
    p.add_box(
        "ground/surface",
        [0., -0.147, -1.],
        [6., 0.147, 9.],
        I,
        false,
    )?;
    let mut feet = [0., 0., 4.];
    for tick in 0..120 {
        p.step()?;
        let motion = p.walk(feet, [0., 0., -0.05])?;
        assert!(
            (motion.feet[2] - feet[2] + 0.05).abs() < 0.001,
            "tick {tick}: {feet:?} => {motion:?}"
        );
        assert_eq!(
            motion.contacts,
            ["ground/surface"],
            "tick {tick}: {motion:?}"
        );
        assert!(motion.grounded, "tick {tick}: {motion:?}");
        feet = motion.feet;
    }
    assert!((feet[2] + 2.).abs() < 0.003, "{feet:?}");
    Ok(())
}

#[test]
fn contacts_survive_handle_reuse_and_replay_has_identical_samples() -> Result<()> {
    let simulate = || -> Result<Vec<u8>> {
        let mut p = floor()?;
        let mut samples = Vec::new();
        for id in ["first", "second"] {
            p.insert_box(
                id,
                BoxBody {
                    kind: BodyKind::Dynamic,
                    center: [2., 0.8, 0.],
                    ..Default::default()
                },
            )?;
            let mut feet = [0., 0., 1.];
            for _ in 0..60 {
                p.step()?;
                let motion = p.walk(feet, [0., 0., -0.05])?;
                feet = motion.feet;
                samples.push((motion, p.body_pose(id)?, p.contacts()));
            }
            assert_eq!(p.contacts().len(), 1);
            p.remove(id)?;
            assert!(p.contacts().is_empty());
        }
        Ok(serde_json::to_vec(&samples)?)
    };
    assert_eq!(simulate()?, simulate()?);
    Ok(())
}
