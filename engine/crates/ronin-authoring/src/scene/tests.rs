use super::*;
use std::fs;
use tempfile::{TempDir, tempdir};

fn run(root: &Path, input: Value) -> Result<Value> {
    let op: Operation = serde_json::from_value(input)?;
    apply(root, &op)
}

fn fixture() -> Result<TempDir> {
    let dir = tempdir()?;
    run(
        dir.path(),
        json!({"op":"prefab.create","prefab":{
            "prefab_id":"box","schema_version":1,
            "components":{"Interaction":{"action":"open","range_m":2,"target":"lid"}},
            "children":[{"id":"lid","components":{"Renderable":{"asset":"wood"}}}]
        }}),
    )?;
    run(
        dir.path(),
        json!({"op":"scene.create","scene":{
            "scene_id":"room","schema_version":1,
            "entities":[{"id":"a","prefab":"box"},{"id":"b","prefab":"box"}]
        }}),
    )?;
    Ok(dir)
}

#[test]
fn patches_do_not_flatten_an_instance_or_modify_its_peers() -> Result<()> {
    let dir = fixture()?;
    let root = dir.path();
    let source = root.join("prefabs/box.prefab.json");
    let original = fs::read(&source)?;
    let info = run(
        root,
        json!({"op":"asset.bind","scene":"room","entity_id":"a/lid","asset_id":"gold"}),
    )?;
    assert_eq!(info["path"], "scenes/room.scene.json");
    for value in [
        json!({"action":"inspect","range_m":4}),
        json!({"range_m":null}),
    ] {
        run(
            root,
            json!({"op":"component.set","scene":"room","entity_id":"a","component":"Interaction","value":value}),
        )?;
    }
    let s = ronin_scene::load(root, "room")?;
    assert_eq!(
        s.document().entities[0].components["Interaction"],
        json!({"action":"inspect"})
    );
    assert!(s.document().entities[1].children.is_empty());
    assert_eq!(
        s.world.component(&"a/lid".into(), "Renderable")?["asset"],
        "gold"
    );
    assert_eq!(
        s.world.component(&"b/lid".into(), "Renderable")?["asset"],
        "wood"
    );
    assert_eq!(fs::read(&source)?, original);
    run(
        root,
        json!({"op":"prefab.set","prefab_id":"box","component":"Interaction","value":{"action":"unlock","range_m":3}}),
    )?;
    let s = ronin_scene::load(root, "room")?;
    let a = s.world.component(&"a".into(), "Interaction")?;
    assert_eq!(a["action"], "inspect");
    assert_eq!(a["range_m"], 3.);
    assert_eq!(a["target"], "a/lid");
    assert_eq!(
        s.world.component(&"b".into(), "Interaction")?["action"],
        "unlock"
    );
    run(
        root,
        json!({"op":"component.remove","scene":"room","entity_id":"a","component":"Interaction"}),
    )?;
    let s = ronin_scene::load(root, "room")?;
    assert_eq!(s.origins["a"]["Interaction"]["action"], "prefab:box");
    Ok(())
}

#[test]
fn empty_patch_attaches_a_component_with_defaults() -> Result<()> {
    let dir = fixture()?;
    let root = dir.path();
    run(
        root,
        json!({"op":"component.set","scene":"room","entity_id":"a","component":"Light","value":{}}),
    )?;
    let s = ronin_scene::load(root, "room")?;
    assert_eq!(s.world.component(&"a".into(), "Light")?["intensity"], 1.);
    assert!(s.world.component(&"b".into(), "Light").is_err());
    Ok(())
}

#[test]
fn nested_create_duplicate_reparent_and_delete() -> Result<()> {
    let dir = fixture()?;
    let root = dir.path();
    run(
        root,
        json!({"op":"entity.create","scene":"room","entity":{"id":"a/lid/key","components":{"Transform":{"translation":[1,2,3]}}}}),
    )?;
    run(
        root,
        json!({"op":"entity.duplicate","scene":"room","entity_id":"a","new_id":"copy"}),
    )?;
    run(
        root,
        json!({"op":"entity.reparent","scene":"room","entity_id":"copy/lid/key","parent":"b"}),
    )?;
    let s = ronin_scene::load(root, "room")?;
    assert_eq!(
        s.world.component(&"copy".into(), "Interaction")?["target"],
        "copy/lid"
    );
    let id = "copy/lid/key".into();
    assert_eq!(s.world.entity(&id)?.parent, Some("b".into()));
    assert_eq!(s.world.transform(&id)?.translation, [1., 2., 3.]);
    let delete = json!({"op":"entity.delete","scene":"room","entity_id":"b"});
    assert!(run(root, delete.clone()).is_err());
    run(
        root,
        json!({"op":"entity.reparent","scene":"room","entity_id":"copy/lid/key","parent":null}),
    )?;
    run(root, delete)?;
    run(
        root,
        json!({"op":"entity.delete","scene":"room","entity_id":"a/lid/key"}),
    )?;
    let s = ronin_scene::load(root, "room")?;
    assert!(s.world.entity(&id)?.parent.is_none());
    assert!(!s.world.contains(&"a/lid/key".into()));
    assert!(!s.world.contains(&"b/lid".into()));
    Ok(())
}

#[test]
fn invalid_documents_leave_the_staged_revision_unchanged() -> Result<()> {
    let dir = fixture()?;
    let root = dir.path();
    let p = root.join("prefabs/box.prefab.json");
    let s = root.join("scenes/room.scene.json");
    let (prefab, scene) = (fs::read(&p)?, fs::read(&s)?);
    for op in [
        json!({"op":"entity.create","scene":"room","entity":{"id":"a/lid"}}),
        json!({"op":"entity.create","scene":"room","entity":{"id":"bad","prefab":"lost"}}),
        json!({"op":"entity.delete","scene":"room","entity_id":"a/lid"}),
        json!({"op":"entity.reparent","scene":"room","entity_id":"a","parent":"a/lid"}),
        json!({"op":"entity.duplicate","scene":"room","entity_id":"b","new_id":"a"}),
        json!({"op":"component.set","scene":"room","entity_id":"a","component":"Camera","value":{"far_m":0.1,"near_m":1}}),
        json!({"op":"component.set","scene":"room","entity_id":"a","component":"Transform","value":{"scale":[1,0,1]}}),
        json!({"op":"component.set","scene":"room","entity_id":"a","component":"Transform","value":{"position":null}}),
        json!({"op":"component.set","scene":"room","entity_id":"a","component":"Hidden","value":{"x":1}}),
        json!({"op":"prefab.set","prefab_id":"box","component":"Interaction","value":{"target":"missing"}}),
        json!({"op":"prefab.create","prefab":{"schema_version":1,"prefab_id":"loop","extends":"loop"}}),
        json!({"op":"prefab.create","prefab":{"schema_version":99,"prefab_id":"loop"}}),
        json!({"op":"scene.create","scene":{"schema_version":1,"scene_id":"room","entities":[]}}),
        json!({"op":"asset.bind","scene":"room","entity_id":"a/lost","asset_id":"gold"}),
        json!({"op":"asset.bind","scene":"../room","entity_id":"a","asset_id":"gold"}),
    ] {
        assert!(run(root, op.clone()).is_err(), "{op}");
        assert_eq!(fs::read(&p)?, prefab);
        assert_eq!(fs::read(&s)?, scene);
        assert!(!root.join("prefabs/loop.prefab.json").exists());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn staged_symlinks_and_hardlinks_are_not_followed() -> Result<()> {
    use std::os::unix::fs::symlink;
    let outer = fixture()?;
    let target = outer.path().join("scenes/room.scene.json");
    let original = fs::read(&target)?;
    let inside = tempdir()?;
    let root = inside.path();
    let request = json!({"op":"entity.create","scene":"room","entity":{"id":"extra"}});
    let scenes = root.join("scenes");
    symlink(outer.path().join("scenes"), &scenes)?;
    assert!(
        run(root, request.clone())
            .unwrap_err()
            .to_string()
            .starts_with("E_PATH")
    );
    fs::remove_file(&scenes)?;
    fs::create_dir(&scenes)?;
    let linked = scenes.join("room.scene.json");
    symlink(&target, &linked)?;
    assert!(
        run(root, request.clone())
            .unwrap_err()
            .to_string()
            .starts_with("E_PATH")
    );
    fs::remove_file(&linked)?;
    fs::hard_link(&target, &linked)?;
    assert!(
        run(root, request)
            .unwrap_err()
            .to_string()
            .starts_with("E_PATH")
    );
    assert_eq!(fs::read(target)?, original);
    Ok(())
}

#[test]
fn strict_wire_contract() {
    for op in [
        json!({"op":"entity.reparent","scene":"room","entity_id":"x"}),
        json!({"op":"component.remove","scene":"room","entity_id":"a","component":"Interaction","unknown":true}),
        json!({"op":"entity.create","scene":"room","entity":{"id":"ok","internal":true}}),
    ] {
        assert!(serde_json::from_value::<Operation>(op).is_err());
    }
    let schema = schemars::schema_for!(Operation).to_value();
    let variants = schema["oneOf"].as_array().unwrap();
    assert_eq!(variants.len(), 10);
    let reparent = variants
        .iter()
        .find(|item| item["properties"]["op"]["const"] == "entity.reparent")
        .unwrap();
    assert!(
        reparent["required"]
            .as_array()
            .unwrap()
            .contains(&json!("parent"))
    );
    assert!(
        reparent["properties"]["parent"]["type"]
            .as_array()
            .is_some_and(|a| a.contains(&json!("null"))),
        "{reparent}"
    );
}
