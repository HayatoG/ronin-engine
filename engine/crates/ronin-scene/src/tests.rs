use super::*;
use std::fs;
use tempfile::{TempDir, tempdir};

fn write(root: &Path, file: &str, data: Value) -> Result<()> {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap())?;
    Ok(fs::write(path, serde_json::to_vec(&data)?)?)
}

const SCENE: &str = "scenes/main.scene.json";
const BASE: &str = "prefabs/chest.prefab.json";
fn base(range: f32) -> Value {
    json!({"schema_version":1,"prefab_id":"chest",
        "components":{"Renderable":{"asset":"shared"},"Interaction":{"action":"open","range_m":range,"target":"lid"}},
        "children":[{"id":"lid","prefab":"panel","components":{"Transform":{"translation":[0,1,0]}}}]})
}

fn fixture() -> Result<TempDir> {
    let dir = tempdir()?;
    let root = dir.path();
    write(root, BASE, base(2.))?;
    write(
        root,
        "prefabs/panel.prefab.json",
        json!({"schema_version":1,"prefab_id":"panel",
        "components":{"Tag":{"value":"wood"}}}),
    )?;
    write(
        root,
        "prefabs/oak.prefab.json",
        json!({"schema_version":1,"prefab_id":"oak","extends":"chest",
        "components":{"Transform":{"scale":[2,2,2]}},
        "children":[{"id":"lid","components":{"Tag":{"value":"oak"}}}]}),
    )?;
    write(
        root,
        SCENE,
        json!({"schema_version":1,"scene_id":"main","entities":[
            {"id":"first","prefab":"oak","components":{"Transform":{"translation":[4,0,0]}}},
            {"id":"second","prefab":"oak","components":{"Interaction":{"range_m":5}},
                "children":[{"id":"lid","components":{"Tag":{"value":"second_lid"}}}]}
        ]}),
    )?;
    Ok(dir)
}

#[test]
fn inherited_fields_live_update_without_losing_overrides_or_identity() -> Result<()> {
    let dir = fixture()?;
    let mut scene = load(dir.path(), "main")?;
    assert_eq!(scene.world.len(), 4);
    let o = &scene.origins["first"];
    assert_eq!(o["Transform"]["rotation_xyzw"], "default");
    assert_eq!(o["Transform"]["scale"], "variant:oak");
    assert_eq!(o["Transform"]["translation"], "instance:first");
    assert_eq!(o["Interaction"]["range_m"], "prefab:chest");
    assert_eq!(
        scene.origins["second"]["Interaction"]["range_m"],
        "instance:second"
    );
    let pos = scene.world.global(&"first/lid".into())?.w_axis.truncate();
    assert_eq!(pos, glam::Vec3::new(4., 2., 0.));
    assert_eq!(
        scene.world.component(&"first/lid".into(), "Tag")?["value"],
        "oak"
    );
    assert_eq!(
        scene.world.component(&"second/lid".into(), "Tag")?["value"],
        "second_lid"
    );
    write(dir.path(), BASE, base(3.))?;
    scene.reload()?;
    for (name, range) in [("first", 3.), ("second", 5.)] {
        let id = EntityId::from(name);
        let interaction = scene.world.component(&id, "Interaction")?;
        assert_eq!(interaction["range_m"], range);
        assert_eq!(interaction["target"], format!("{name}/lid"));
        assert_eq!(scene.world.component(&id, "Renderable")?["asset"], "shared");
    }
    Ok(())
}

#[test]
fn duplicate_reparent_failed_reload_and_undo_are_atomic() -> Result<()> {
    let dir = fixture()?;
    let mut s = load(dir.path(), "main")?;
    let original = s.world.snapshot();
    s.duplicate("first", "copy")?;
    assert_eq!(
        s.world.component(&"copy".into(), "Interaction")?["target"],
        "copy/lid"
    );
    assert_eq!(
        s.world.entity(&"copy/lid".into())?.parent,
        Some("copy".into())
    );
    let after = s.world.snapshot();
    s.reparent("copy/lid", Some("second"))?;
    assert_eq!(
        s.world.entity(&"copy/lid".into())?.parent,
        Some("second".into())
    );
    let current = s.world.snapshot();
    assert!(s.reparent("second", Some("copy/lid")).is_err());
    assert!(s.duplicate("first", "copy").is_err());
    write(
        dir.path(),
        BASE,
        json!({"schema_version":1,"prefab_id":"chest","extends":"oak"}),
    )?;
    assert!(s.reload().is_err());
    assert_eq!(s.world.snapshot(), current);
    s.undo()?;
    assert_eq!(s.world.snapshot(), after);
    s.undo()?;
    assert_eq!(s.world.snapshot(), original);
    assert!(s.undo().is_err());
    Ok(())
}

#[test]
fn migration_is_in_memory_and_future_versions_do_not_replace_the_world() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    write(
        root,
        SCENE,
        json!({"schema_version":0,"id":"main","entities":[
            {"id":"solo","transform":{"rotation":[0,0,0,1],"translation":[1,0,0]}}
        ]}),
    )?;
    let source = fs::read(root.join(SCENE))?;
    let mut s = load(root, "main")?;
    assert_eq!(s.document().schema_version, 1);
    assert_eq!(s.migrated, [SCENE]);
    assert_eq!(source, fs::read(root.join(SCENE))?);
    write(
        root,
        SCENE,
        json!({"schema_version":2,"scene_id":"main","entities":[]}),
    )?;
    assert!(s.reload().is_err());
    assert_eq!(s.world.transform(&"solo".into())?.translation, [1., 0., 0.]);
    Ok(())
}

#[test]
fn reject_recursive_prefabs_unknown_fields_dangling_references_and_paths() -> Result<()> {
    let dir = fixture()?;
    let root = dir.path();
    assert!(load(root, "../main").is_err());
    for entity in [
        json!({"id":"a","prefab":"unknown"}),
        json!({"id":"a","prefab":"../chest"}),
        json!({"id":"a","components":{"Parent":{"entity":"missing"}}}),
        json!({"id":"a","components":{"Transform":{"postion":[0,0,0]}}}),
        json!({"id":"a","components":{"Parent":{"entity":1}}}),
        json!({"id":"a","components":{"Renderable":{}}}),
        json!({"id":"a","components":{"NotRegistered":{}}}),
        json!({"id":"a","bad":true}),
        json!({"id":"a","prefab":"oak","children":[{"id":"lid","prefab":"oak"}]}),
    ] {
        write(
            root,
            SCENE,
            json!({"schema_version":1,"scene_id":"main","entities":[entity]}),
        )?;
        assert!(load(root, "main").is_err(), "accepted {entity}");
    }
    write(
        root,
        SCENE,
        json!({"schema_version":1,"scene_id":"main","entities":[]}),
    )?;
    assert!(load(root, "main")?.world.is_empty());
    Ok(())
}

#[test]
fn generated_contract_has_recursive_children_and_partial_component_fields() {
    let defs = schemas();
    for key in ["scene.v1", "prefab.v1"] {
        let entity = &defs[key]["$defs"]["Entity"];
        assert_eq!(
            entity["properties"]["children"]["items"]["$ref"],
            "#/$defs/Entity"
        );
        let fields = &entity["properties"]["components"];
        assert_eq!(fields["additionalProperties"], false);
        assert_eq!(
            fields["properties"]["Transform"]["properties"]["translation"]["minItems"],
            3
        );
        assert_eq!(
            fields["properties"]["Interaction"]["properties"]["range_m"]["minimum"],
            0
        );
    }
}

#[test]
fn standalone_prefab_checks_accept_external_references_and_migrate_in_memory() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    assert!(validate_prefabs(root)?.is_empty());
    write(
        root,
        BASE,
        json!({"schema_version":0,"id":"chest",
            "parent":"external_parent","components":{"Interaction":{"target":"external_target"}}
        }),
    )?;
    let original = fs::read(root.join(BASE))?;
    write(
        root,
        "prefabs/variant.prefab.json",
        json!({
            "schema_version":0,"id":"variant","base":"chest",
            "components":{"Interaction":{"action":"open"}}
        }),
    )?;
    assert_eq!(
        validate_prefabs(root)?,
        [BASE, "prefabs/variant.prefab.json"]
    );
    assert_eq!(fs::read(root.join(BASE))?, original);
    Ok(())
}

#[test]
fn reject_unreferenced_prefabs_with_invalid_versions_cycles_or_structure() -> Result<()> {
    let dir = fixture()?;
    let root = dir.path();
    const UNUSED: &str = "prefabs/unused.prefab.json";
    for (data, code) in [
        (
            json!({"schema_version":99,"prefab_id":"unused"}),
            "E_VERSION",
        ),
        (json!({"schema_version":1,"prefab_id":"chest"}), "E_ID"),
        (
            json!({"schema_version":1,"prefab_id":"unused","extends":"missing"}),
            "E_REFERENCE",
        ),
        (
            json!({"schema_version":1,"prefab_id":"unused","children":[{"id":"nested","prefab":"unused"}]}),
            "E_PREFAB_CYCLE",
        ),
        (
            json!({"schema_version":1,"prefab_id":"unused","children":[{"id":"lid"},{"id":"lid"}]}),
            "E_ID",
        ),
        (
            json!({"schema_version":1,"prefab_id":"unused","extra":true}),
            "E_PREFAB",
        ),
        (
            json!({"schema_version":1,"prefab_id":"unused","components":{"RigidBody":{"kind":"ghost"}}}),
            "E_COMPONENT",
        ),
        (
            json!({"schema_version":1,"prefab_id":"unused","components":{"Light":{"color":[0,1,2]}}}),
            "E_COMPONENT",
        ),
        (
            json!({"schema_version":1,"prefab_id":"unused","components":{"Transform":{"scale":[1,0,1]}}}),
            "E_TRANSFORM",
        ),
    ] {
        write(root, UNUSED, data)?;
        let err = validate_prefabs(root).unwrap_err();
        assert!(err.to_string().contains(code), "{err}");
    }
    write(
        root,
        UNUSED,
        json!({"schema_version":1,"prefab_id":"unused","extends":"cycle"}),
    )?;
    write(
        root,
        "prefabs/cycle.prefab.json",
        json!({"schema_version":1,"prefab_id":"cycle","extends":"unused"}),
    )?;
    assert!(load(root, "main").is_ok());
    assert!(
        validate_prefabs(root)
            .unwrap_err()
            .to_string()
            .contains("E_PREFAB_CYCLE")
    );
    Ok(())
}
