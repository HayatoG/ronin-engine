use anyhow::Result;
use glam::{Mat4, Quat, Vec3};
use ronin_asset::{AssetBundle, Clip, Interpolation, Node, Track, TrackValues};

fn hinge() -> AssetBundle {
    let base = Node {
        id: "chest".into(),
        translation: [1., 0., 0.],
        ..Default::default()
    };
    let lid = Node {
        id: "lid".into(),
        translation: [0., 0.5, -0.2],
        parent: Some(0),
        ..Default::default()
    };
    let handle = Node {
        id: "handle".into(),
        translation: [0., 0., 1.],
        parent: Some(1),
        ..Default::default()
    };
    let turn = Quat::from_rotation_x(-100f32.to_radians());
    AssetBundle {
        nodes: vec![base, lid, handle],
        clips: vec![Clip::rotation(
            "open",
            1,
            vec![0., 1.],
            vec![Quat::IDENTITY.to_array(), turn.to_array()],
        )],
        ..Default::default()
    }
}

#[test]
fn lid_rotates_one_hundred_degrees_around_its_own_origin() -> Result<()> {
    let bundle = hinge();
    bundle.validate()?;
    let pivot = Vec3::new(1., 0.5, -0.2);
    assert_eq!(bundle.clips[0].duration(), 1.);
    for (time, degrees) in [(-1., 0f32), (0., 0.), (0.5, 50.), (1., 100.), (1.75, 100.)] {
        let pose = bundle.sample(0, time)?;
        let matrices = bundle.world_matrices(&pose)?;
        let origin = |i: usize| Mat4::from_cols_array(&matrices[i]).transform_point3(Vec3::ZERO);
        let (sin, cos) = degrees.to_radians().sin_cos();
        assert!(origin(1).distance(pivot) < 1e-5);
        assert!(origin(2).distance(pivot + Vec3::new(0., sin, cos)) < 1e-5);
    }
    assert_eq!(bundle.nodes[1].rotation, Quat::IDENTITY.to_array());
    Ok(())
}

#[test]
fn step_nonuniform_keys_and_time_scaled_cubic_spline() -> Result<()> {
    let mut bundle = hinge();
    bundle.clips[0].tracks = vec![
        Track {
            node: 0,
            times: vec![0., 0.2, 2.],
            interpolation: Interpolation::Step,
            values: TrackValues::Scale(vec![[1.; 3], [2.; 3], [3.; 3]]),
        },
        Track {
            node: 1,
            times: vec![0.1, 2.1],
            interpolation: Interpolation::CubicSpline,
            values: TrackValues::Translation(vec![
                [0.; 3], [0.; 3], [1.; 3], [0.; 3], [1.; 3], [0.; 3],
            ]),
        },
        Track {
            node: 1,
            times: vec![0., 1.],
            interpolation: Interpolation::CubicSpline,
            values: TrackValues::Rotation(vec![
                [0.; 4],
                [0., 0., 0., 1.],
                [0.; 4],
                [0.; 4],
                [0., 0., 1., 0.],
                [0.; 4],
            ]),
        },
    ];
    assert_eq!(bundle.sample(0, 0.19)?[0].scale, [1.; 3]);
    assert_eq!(bundle.sample(0, 0.2)?[0].scale, [2.; 3]);
    assert_eq!(bundle.sample(0, 5.)?[0].scale, [3.; 3]);
    assert!((bundle.sample(0, 1.1)?[1].translation[0] - 0.75).abs() < 1e-6);
    let q = Quat::from_array(bundle.sample(0, 0.5)?[1].rotation);
    assert!(q.is_normalized() && (q * Vec3::X).distance(Vec3::Y) < 1e-5);
    Ok(())
}

#[test]
fn invalid_tracks_and_broken_hierarchies_fail() {
    for edit in [
        |b: &mut AssetBundle| b.clips[0].tracks[0].times[1] = 0.,
        |b: &mut AssetBundle| b.clips[0].tracks[0].node = 5,
        |b: &mut AssetBundle| b.clips[0].tracks[0].values = TrackValues::Rotation(vec![[0.; 4]; 2]),
        |b: &mut AssetBundle| b.nodes[0].parent = Some(2),
        |b: &mut AssetBundle| b.clips[0].tracks[0].interpolation = Interpolation::CubicSpline,
    ] {
        let mut bundle = hinge();
        edit(&mut bundle);
        assert!(bundle.validate().is_err());
    }
    let bundle = hinge();
    assert!(bundle.sample(0, f32::NAN).is_err());
    let mut nodes = bundle.nodes.clone();
    nodes.swap(0, 2);
    assert!(bundle.world_matrices(&nodes).is_err());
}
