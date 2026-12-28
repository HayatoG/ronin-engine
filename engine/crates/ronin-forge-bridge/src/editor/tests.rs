use super::*;
use std::fs;
use tempfile::TempDir;

fn fixture(ids: &[&str]) -> Result<TempDir> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let dir = tempfile::tempdir()?;
    let mut catalog = forge::json_input(&fixture.join("assets/manifest.json"))?;
    let rows = catalog["assets"].as_array_mut().unwrap();
    rows.retain(|row| ids.contains(&row["id"].as_str().unwrap()));
    assert_eq!(rows.len(), ids.len());
    for row in rows {
        for key in ["source", "glb", "manifest"] {
            let relative = row[key].as_str().unwrap();
            publish(
                &dir.path().join(relative),
                &fs::read(fixture.join(relative))?,
                false,
            )?;
        }
    }
    publish(
        &dir.path().join("assets/manifest.json"),
        &serde_json::to_vec(&catalog)?,
        false,
    )?;
    Ok(dir)
}

fn op(document: Value) -> Result<Operation> {
    Ok(serde_json::from_value(document)?)
}

fn runtime(root: &Path, id: &str) -> Result<AssetBundle> {
    let folder = root.join("assets/runtime").join(id);
    ronin_asset_io::load(
        &fs::read(folder.join("model.glb"))?,
        &fs::read(folder.join("model.ronin.json"))?,
    )
}

fn set_width(revision: &Value, width: f32) -> Result<Operation> {
    op(
        json!({"op":"forge.set_parameter","asset_id":"narrow","expected_asset_revision":revision,
        "parameter":"clear_width_m","value":width}),
    )
}

#[test]
fn width_changes_real_colliders_and_stale_revisions_are_refused() -> Result<()> {
    let dir = fixture(&["narrow"])?;
    let root = dir.path();
    let read = || -> Result<Value> {
        bake::collision::corridor(&runtime(root, "narrow")?, 0.35, 1.8, 0.02)
    };
    let original = inspect(root, "narrow")?;
    assert_eq!(original["parameters"]["clear_width_m"], 0.65);
    assert_eq!(read()?["passes"], false);
    let edit = set_width(&original["asset_revision"], 0.9)?;
    let report = apply(root, &edit)?;
    let after = inspect(root, "narrow")?;
    assert_ne!(original["asset_revision"], after["asset_revision"]);
    assert_eq!(report["asset_revision"], after["asset_revision"]);
    assert_eq!(report["asset_revision"], runtime(root, "narrow")?.revision);
    assert_eq!(
        report["source_hash"],
        forge::hash(&fs::read(root.join("assets/source/narrow.forge.json"))?)
    );
    let corridor = read()?;
    assert_eq!(corridor["passes"], true);
    assert!((corridor["clear_width_m"].as_f64().unwrap() - 0.9).abs() < 1e-5);
    assert_eq!(
        forge::error_code(&apply(root, &edit).unwrap_err()),
        "E_REVISION_CONFLICT"
    );
    assert!(apply(root, &set_width(&after["asset_revision"], -1.)?).is_err());
    assert_eq!(after, inspect(root, "narrow")?);
    assert!(!root.join("assets/source/.forge").exists());
    Ok(())
}

fn lantern() -> Result<Operation> {
    op(json!({"op":"forge.create","asset_id":"lantern","recipe":{
        "schema_version":1,"materials":{"gold":[1.0,0.7,0.1,1.0]},
        "nodes":{"frame":{"kind":"box","size":[0.2,0.3,0.2],"material":"gold"}}
    }}))
}

#[test]
fn new_recipe_validates_explicit_terms_and_preserves_them_on_fork() -> Result<()> {
    let dir = fixture(&[])?;
    let root = dir.path();
    let mut request = serde_json::to_value(lantern()?)?;
    for invalid in ["  ", "CC0-1.0\nMIT", &"x".repeat(513)] {
        request["license"] = json!(invalid);
        let err = apply(root, &op(request.clone())?).unwrap_err();
        assert!(err.to_string().contains("E_LICENSE"));
        assert!(!root.join("assets/source/lantern.forge.json").exists());
    }
    request["license"] = json!("CC0-1.0");
    let created = apply(root, &op(request)?)?;
    assert_eq!(inspect(root, "lantern")?["license"], "CC0-1.0");
    let fork = op(
        json!({"op":"asset.fork","asset_id":"lantern","new_id":"second",
        "expected_asset_revision":created["asset_revision"]}),
    )?;
    apply(root, &fork)?;
    assert_eq!(inspect(root, "second")?["license"], "CC0-1.0");
    Ok(())
}

#[test]
fn new_fork_changes_material_and_piece_only_in_new_asset() -> Result<()> {
    let dir = fixture(&[])?;
    let root = dir.path();
    let source = apply(root, &lantern()?)?;
    assert_eq!(
        inspect(root, "lantern")?["license"],
        "LicenseRef-Ronin-Local"
    );
    assert_eq!(source["collider_count"], 1);
    assert!(apply(root, &lantern()?).is_err());
    let fork = op(
        json!({"op":"asset.fork","asset_id":"lantern","new_id":"second",
        "expected_asset_revision":source["asset_revision"]}),
    )?;
    let copy = apply(root, &fork)?;
    assert_eq!(copy["asset_revision"], source["asset_revision"]);
    assert_eq!(copy["source_hash"], source["source_hash"]);
    assert_eq!(copy["asset_id"], "second");
    assert!(apply(root, &fork).is_err());
    let before = runtime(root, "lantern")?;
    assert_eq!(before, runtime(root, "second")?);
    let edit = op(json!({"op":"forge.apply","asset_id":"second",
    "expected_asset_revision":copy["asset_revision"],"operations":[
        {"op":"recipe.set_material","material":"gold","color":[0.1,0.85,0.3,1.0]},
        {"op":"recipe.append_modifier","target":"frame","modifier":{
            "op":"extrude_faces","selection":{"by":"faces","indices":[0]},"expected":1,"distance":0.025
        }}
    ]}))?;
    let report = apply(root, &edit)?;
    assert_ne!(report["source_hash"], source["source_hash"]);
    let local = runtime(root, "second")?;
    assert_ne!(before.materials, local.materials);
    assert_ne!(before.node_bounds()?, local.node_bounds()?);
    assert_ne!(before.colliders, local.colliders);
    assert_eq!(before, runtime(root, "lantern")?);
    assert_eq!(
        source["asset_revision"],
        inspect(root, "lantern")?["asset_revision"]
    );
    Ok(())
}

#[test]
fn mixed_glb_edits_preserve_skinned_animation_and_selected_identity() -> Result<()> {
    let dir = fixture(&["hero"])?;
    let root = dir.path();
    let info = inspect(root, "hero")?;
    assert_eq!(info["asset_revision"], info["source_hash"]);
    let helmet = info["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "Helmet")
        .unwrap();
    let before = runtime(root, "hero")?;
    let edit = op(json!({"op":"forge.apply","asset_id":"hero",
    "expected_asset_revision":info["asset_revision"],"operations":[
        {"op":"character.edit_region","accessor":info["regions"][0]["accessor"],
         "positions":[{"vertex":0,"position":[0.1,1.6,0.04]}],"expected_hash":info["source_hash"]},
        {"op":"node.scale_local","target":helmet["id"],"factor":[1.15,1.15,1.15],
         "scope":"instance","pivot":"local_origin"}
    ]}))?;
    let report = apply(root, &edit)?;
    let after = runtime(root, "hero")?;
    let inspected = inspect(root, "hero")?;
    assert_eq!(after.nodes[3].scale, [1.15; 3]);
    assert_eq!(after.nodes[4], before.nodes[4]);
    assert_eq!(after.clips, before.clips);
    assert_eq!(after.skins, before.skins);
    assert_ne!(after.meshes[0], before.meshes[0]);
    assert_ne!(report["asset_revision"], info["asset_revision"]);
    assert_eq!(report["asset_revision"], inspected["source_hash"]);
    assert!(apply(root, &edit).is_err());
    Ok(())
}

#[test]
fn duplicates_corruption_and_path_escapes_fail_before_writing() -> Result<()> {
    let dir = fixture(&["narrow"])?;
    let root = dir.path();
    let index = root.join("assets/manifest.json");
    let old = fs::read(&index)?;
    let mut spec = forge::json_input(&index)?;
    let mut duplicate = spec.clone();
    duplicate["assets"]
        .as_array_mut()
        .unwrap()
        .push(spec["assets"][0].clone());
    fs::write(&index, serde_json::to_vec(&duplicate)?)?;
    assert!(inspect(root, "narrow").is_err());
    spec["assets"][0]["source"] = json!("assets/../../narrow.forge.json");
    fs::write(&index, serde_json::to_vec(&spec)?)?;
    assert!(inspect(root, "narrow").is_err());
    fs::write(&index, &old)?;
    let path = root.join("assets/source/lantern.forge.json");
    fs::write(&path, b"keep")?;
    assert!(apply(root, &lantern()?).is_err());
    assert_eq!(fs::read(path)?, b"keep");
    let mut bad = serde_json::to_value(lantern()?)?;
    bad["asset_id"] = json!("../lantern");
    assert!(apply(root, &op(bad.clone())?).is_err());
    bad["extra"] = json!(true);
    assert!(op(bad).is_err());
    fs::write(root.join("assets/source/narrow.forge.json"), b"bad")?;
    assert!(inspect(root, "narrow").is_err());
    assert_eq!(fs::read(index)?, old);
    let schema = serde_json::to_string(&schemars::schema_for!(Operation))?;
    for name in [
        "forge.set_parameter",
        "recipe.set_material",
        "character.edit_region",
        "node.scale_local",
    ] {
        assert!(schema.contains(name), "{name}");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn symbolic_links_in_source_and_new_destinations_are_rejected() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = fixture(&["narrow"])?;
    let root = dir.path();
    let source = root.join("assets/source");
    let original = root.join("original");
    fs::rename(&source, &original)?;
    symlink(&original, &source)?;
    assert!(inspect(root, "narrow").is_err());
    assert!(apply(root, &lantern()?).is_err());
    assert!(!original.join("lantern.forge.json").exists());
    fs::remove_file(&source)?;
    fs::rename(&original, &source)?;
    let outside = tempfile::tempdir()?;
    symlink(outside.path(), root.join("assets/runtime/lantern"))?;
    assert!(apply(root, &lantern()?).is_err());
    assert_eq!(fs::read_dir(outside.path())?.count(), 0);
    assert!(!source.join("lantern.forge.json").exists());
    Ok(())
}

#[test]
fn producer_metadata_cannot_mask_a_new_glb_source_revision() -> Result<()> {
    let dir = fixture(&["hero"])?;
    let root = dir.path();
    let encoded = fs::read(root.join("assets/runtime/hero/model.glb"))?;
    fs::write(root.join("assets/source/hero.glb"), &encoded)?;
    let index = root.join("assets/manifest.json");
    let mut inventory = forge::json_input(&index)?;
    inventory["assets"][0]["source_hash"] = json!(forge::hash(&encoded));
    fs::write(index, serde_json::to_vec(&inventory)?)?;
    let info = inspect(root, "hero")?;
    assert_ne!(info["asset_revision"], info["runtime_revision"]);
    let edit = op(
        json!({"op":"forge.apply","asset_id":"hero","expected_asset_revision":info["asset_revision"],
        "operations":[{"op":"node.scale_local","target":"Helmet","factor":[1.12,1,1],
            "scope":"instance","pivot":"local_origin"}]}),
    )?;
    let report = apply(root, &edit)?;
    assert_ne!(report["asset_revision"], info["asset_revision"]);
    assert_eq!(report["runtime_revision"], info["runtime_revision"]);
    assert_eq!(runtime(root, "hero")?.nodes[3].scale, [1.12, 1., 1.]);
    assert_eq!(
        forge::error_code(&apply(root, &edit).unwrap_err()),
        "E_REVISION_CONFLICT"
    );
    Ok(())
}
