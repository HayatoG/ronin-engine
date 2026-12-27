use super::*;

fn near(v: &Value, want: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < 1e-5, "{v} vs {want}");
}

#[test]
fn instances_and_stable_ids_survive_valid_replacement() -> Result<()> {
    let mut client = Client::open("chest")?;
    let original = Arc::clone(&client.live);
    let placements = client.instances.clone();
    let proof = reload(&mut client)?;
    assert_ne!(original.bundle.revision, client.bundle().revision);
    assert!(!Arc::ptr_eq(&original, &client.live));
    assert_eq!(client.instances, placements);
    assert_eq!(proof["changes"]["removed"], json!(["keyhole"]));
    assert_eq!(proof["changes"]["incompatible"], json!(["latch"]));
    assert_eq!(proof["changes"]["preserved"], json!(["chest-0", "chest-1"]));
    assert_ne!(
        original.bundle.materials[0].roughness,
        client.bundle().materials[0].roughness
    );
    Ok(())
}

#[test]
fn bad_updates_do_not_mutate_snapshot_instances_or_last_change() -> Result<()> {
    let mut client = Client::open("chest")?;
    let old = Arc::clone(&client.live);
    let placements = client.placements()?;
    for i in 0..9 {
        let mut b = old.bundle.clone();
        if i != 0 {
            b.revision.push_str("-candidate");
        }
        match i {
            0 => b.materials[0].roughness = 0.5,
            1 => b.version += 1,
            2 => b.nodes[old.nodes["lid"]].id = "removed".into(),
            3 => b.nodes[old.nodes["lid"]].parent = Some(old.nodes["base"]),
            4 => b.clips[0].id = "new-clip".into(),
            5 => b.clips[0].tracks[0].node = old.nodes["base"],
            6 => b.lods[0].mesh = usize::MAX,
            7 => b.colliders.clear(),
            _ => b.nodes[0].mesh = Some(usize::MAX),
        }
        assert!(client.replace(&b).is_err(), "case {i}");
        assert!(Arc::ptr_eq(&client.live, &old));
        assert_eq!(client.placements()?, placements);
        assert_eq!(client.changes(), &Value::Null);
    }
    Ok(())
}

#[cfg(feature = "runtime")]
#[test]
fn t16_mismatched_manifest_and_out_of_range_table_are_atomic() -> Result<()> {
    let mut client = Client::open("chest")?;
    let active = Arc::clone(&client.live);
    let (glb, manifest) = source::pair("chest")?;
    let (_, wrong) = source::pair("door")?;
    let mut mismatched: ronin_asset::Manifest = serde_json::from_slice(&manifest)?;
    mismatched.nodes.insert("lid".into(), usize::MAX);
    let mut decoded = ronin_asset_io::decode(&glb)?;
    let original = decoded.clone();
    assert!(
        mismatched
            .clone()
            .attach(&mut decoded)
            .unwrap_err()
            .to_string()
            .starts_with("E_REFERENCE")
    );
    assert_eq!(decoded, original);
    let mut future: ronin_asset::Manifest = serde_json::from_slice(&manifest)?;
    future.version += 1;
    // Even a correctly sealed manifest for these exact bytes must agree
    // with the revision embedded in the GLB.
    let mut other_revision = active.bundle.clone();
    other_revision.revision.push_str("-different");
    let stale = ronin_asset_io::encode_manifest(&other_revision, "game-static", &glb)?;
    for (bad, code) in [
        (wrong, "E_INTEGRITY"),
        (stale, "E_REVISION_CONFLICT"),
        (serde_json::to_vec(&mismatched)?, "E_INTEGRITY"),
        (serde_json::to_vec(&future)?, "E_VERSION"),
    ] {
        let err = client.replace_pair(&glb, &bad).unwrap_err();
        assert!(err.to_string().starts_with(code), "{err}");
        assert!(Arc::ptr_eq(&active, &client.live));
        assert_eq!(client.placements()?.len(), 2);
    }
    client.replace_pair(&glb, &manifest)?;
    assert_eq!(client.bundle(), &active.bundle);
    Ok(())
}

#[test]
fn hero_skin_uv_orientation_pose_and_shared_lods() -> Result<()> {
    let client = Client::open("hero")?;
    let snapshot = client.snapshot()?;
    let material = &snapshot["textures"]["Corners"]["base"];
    assert_eq!(
        material["corners_rgba"],
        json!([
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255]
        ])
    );
    assert_eq!(material["sampler"]["mag_filter"], "nearest");
    let pose = &snapshot["poses"]["turn"][4];
    let helmet = &pose["positions"]["Helmet"][0][0];
    near(&helmet[0], 0.);
    near(&helmet[1], 1.7);
    near(&helmet[2], -0.1);
    near(&pose["positions"]["Body"][0][0][0], 0.02);
    near(&pose["positions"]["Body"][0][0][2], -0.10);
    near(&pose["positions"]["Spare"][0][0][0], 0.90);
    near(&pose["matrices"]["Head"][2], -1.);
    assert_eq!(pose["orientation"]["Helmet"]["flipped"], false);
    assert_eq!(
        snapshot["bindings"]["Helmet"]["mesh"],
        snapshot["bindings"]["Spare"]["mesh"]
    );
    for level in ["0", "1", "2"] {
        assert_eq!(
            snapshot["levels"]["Face and torso"][level]["shares_base"],
            true
        );
    }
    let mesh = client.bundle().nodes[client.live.nodes["Helmet"]]
        .mesh
        .unwrap();
    let uv = client.bundle().meshes[mesh].primitives[0]
        .uv_set(0)
        .unwrap();
    assert_eq!(uv[..4], [[1., 1.], [0., 1.], [0., 0.], [1., 0.]]);
    Ok(())
}

#[test]
fn hinges_and_local_colliders_follow_animation() -> Result<()> {
    let chest = Client::open("chest")?.snapshot()?;
    for (k, sample) in chest["poses"]["open"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let lid = &sample["matrices"]["lid"];
        near(&lid[13], 0.52);
        near(&lid[14], -0.34);
        near(&lid[9], (k as f64 * 25.).to_radians().sin());
        assert_eq!(sample["bounds"]["base"], chest["bounds"]["base"]);
    }
    let lid = &chest["poses"]["open"][4]["colliders"]["lid"];
    assert!(lid["max"][1].as_f64().unwrap() > 1.2);
    for (name, width) in [("door", 0.90), ("narrow", 0.65)] {
        let scene = Client::open(name)?.snapshot()?;
        let last = &scene["poses"]["open"][4];
        let shapes = &last["colliders"];
        let gap = shapes["pillar_right"]["min"][0].as_f64().unwrap()
            - shapes["pillar_left"]["max"][0].as_f64().unwrap();
        assert!((gap - width).abs() < 1e-5);
        assert_eq!(gap >= 2. * (0.35 + 0.02), name == "door");
        near(&last["matrices"]["gate"][2], -1.);
        assert!(shapes["gate"]["max"][0].as_f64().unwrap() < -width / 2.);
    }
    Ok(())
}
