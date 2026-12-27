use anyhow::Result;
use ronin_verify::{pose, sample_times};
use serde_json::{Value, json};

fn hero() -> Result<(Value, Vec<u8>)> {
    ronin_gltf::parse(&ronin_fixtures::generate()?["hero.glb"])
}

fn close(actual: [f32; 3], expected: [f32; 3]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() <= 1e-5, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn analytic_helmet_smile_and_transition_in_three_poses() -> Result<()> {
    let (doc, bin) = hero()?;
    let mut enlarged = doc.clone();
    enlarged["nodes"][3]["scale"] = json!([1.15, 1.15, 1.15]);
    let times = sample_times(&doc, &bin, 0)?;
    assert_eq!(times, [0., 0.5, 1.]);
    for t in times {
        let before = pose(&doc, &bin, Some(0), t)?;
        let after = pose(&enlarged, &bin, Some(0), t)?;
        let (s, c) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
        close(before.pivots[3], [0., 1.7, 0.]);
        close(after.pivots[3], [0., 1.7, 0.]);
        close(before.vertices[3][0], [0.1 * c, 1.7, -0.1 * s]);
        close(after.vertices[3][0], [0.115 * c, 1.7, -0.115 * s]);
        close(
            after.vertices[2][0],
            [0.1 * c + 0.02 * t * s, 1.6, -0.1 * s + 0.02 * t * c],
        );
        close(after.vertices[2][1], [-0.05 * (1. + c), 1.35, 0.05 * s]);
        close(after.vertices[4][0], [0.9, 1.7, 0.]);
        assert_eq!(before.vertices[2], after.vertices[2]);
        assert_eq!(before.vertices[4], after.vertices[4]);
    }
    Ok(())
}

#[test]
fn missing_inverse_binds_are_identity_and_primitives_concatenate() -> Result<()> {
    let (mut doc, bin) = hero()?;
    doc["skins"][0]
        .as_object_mut()
        .unwrap()
        .remove("inverseBindMatrices");
    let body = doc["meshes"][0]["primitives"].as_array_mut().unwrap();
    body.push(body[0].clone());
    let rest = pose(&doc, &bin, None, 0.)?;
    assert_eq!(rest.vertices[2].len(), 12);
    close(rest.vertices[2][0], [0.1, 3.1, 0.]);
    close(rest.vertices[2][1], [-0.1, 2.1, 0.]);
    close(rest.vertices[2][6], [0.1, 3.1, 0.]);
    let final_pose = pose(&doc, &bin, Some(0), 1.)?;
    close(final_pose.vertices[2][0], [0.02, 3.1, -0.1]);
    Ok(())
}

#[test]
fn nonuniform_parent_trs_reaches_the_animated_child() -> Result<()> {
    let (mut doc, bin) = hero()?;
    doc["nodes"][0]["translation"] = json!([2, 1, 3]);
    doc["nodes"][0]["scale"] = json!([3, 2, 1]);
    let first = pose(&doc, &bin, Some(0), -1.)?;
    let last = pose(&doc, &bin, Some(0), 2.)?;
    close(first.vertices[3][0], [2.3, 4.4, 3.]);
    close(last.vertices[3][0], [2., 4.4, 2.9]);
    close(first.pivots[3], last.pivots[3]);
    Ok(())
}

#[test]
fn rejects_unknown_tracks_unpaired_influences_and_out_of_palette_joints() -> Result<()> {
    let (doc, mut bin) = hero()?;
    assert!(pose(&doc, &bin, Some(42), 0.).is_err());
    assert!(pose(&doc, &bin, Some(0), f32::NAN).is_err());
    let mut unsupported = doc.clone();
    unsupported["animations"][0]["samplers"][0]["interpolation"] = json!("UNKNOWN");
    assert!(pose(&unsupported, &bin, Some(0), 0.).is_err());
    let mut extra = doc.clone();
    extra["meshes"][0]["primitives"][0]["attributes"]["JOINTS_1"] =
        doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].clone();
    assert!(pose(&extra, &bin, Some(0), 0.).is_err());
    let id = doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"]
        .as_u64()
        .unwrap() as usize;
    let view = doc["accessors"][id]["bufferView"].as_u64().unwrap() as usize;
    let offset = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
    bin[offset] = 2;
    assert!(pose(&doc, &bin, None, 0.).is_err());
    Ok(())
}
