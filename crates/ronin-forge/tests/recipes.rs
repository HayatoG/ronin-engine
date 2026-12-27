use anyhow::Result;
use ronin_forge::model::{Builder, recipe};
use std::path::Path;

#[test]
fn t09_rebuild_uses_only_geometry_inputs() -> Result<()> {
    let mut chest = recipe(Path::new("../../examples/chest/chest.forge.json"))?;
    let mut builder = Builder::default();
    let old = builder.build(&chest)?;
    let old_count = builder.misses;
    chest.parameters.insert("width_m".into(), 1.75);
    let new = builder.build(&chest)?;
    assert!(builder.hits > 0 && builder.misses > 0 && builder.misses < old_count);
    assert!(builder.packed_reused > 0);
    let unchanged = builder.build(&chest)?;
    assert_eq!(unchanged, new);
    assert_eq!((builder.misses, builder.packed_rebuilt), (0, 0));
    let rebuilt = Builder::default().build(&chest)?;
    assert_eq!(new, rebuilt);
    assert_eq!(ronin_gltf::encode(&new)?, ronin_gltf::encode(&rebuilt)?);
    assert_ne!(old.revision, new.revision);
    for id in ["hinge_left", "hinge_right", "lid", "latch"] {
        let a = old.nodes.iter().find(|n| n.id == id).unwrap();
        let b = new.nodes.iter().find(|n| n.id == id).unwrap();
        if id.starts_with("hinge") {
            assert_ne!(a.translation, b.translation);
        }
        let equal = old.meshes[a.mesh.unwrap()] == new.meshes[b.mesh.unwrap()];
        assert_eq!(equal, id != "lid");
    }
    Ok(())
}

#[test]
fn door_variants_are_reproducible_across_process_caches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for name in ["door", "narrow"] {
        let r = recipe(Path::new(&format!("../../examples/door/{name}.forge.json")))?;
        let mut builder = Builder::cached(dir.path());
        let bundle = builder.build(&r)?;
        let mut warm = Builder::cached(dir.path());
        assert_eq!(bundle, warm.build(&r)?);
        assert_eq!(warm.misses, 0);
        let bytes = ronin_gltf::encode(&bundle)?;
        ronin_forge::SourceAsset::parse(bytes)?;
    }
    Ok(())
}

#[test]
fn transform_only_edits_reuse_packed_vertices_and_reject_cycles() -> Result<()> {
    let mut r: ronin_forge::model::Recipe = serde_json::from_value(serde_json::json!({
        "schema_version":1,"parameters":{"x":1.0},"materials":{"oak":[0.4,0.2,0.1,1.0]},
        "nodes":{"piece":{"kind":"box","size":[1,1,1],"pivot":["x",0,0],"material":"oak"},
        "copy":{"instance":"piece","pivot":[2,0,0]}}
    }))?;
    let mut builder = Builder::default();
    let a = builder.build(&r)?;
    assert_eq!(a.meshes.len(), 1);
    r.parameters.insert("x".into(), 4.);
    let b = builder.build(&r)?;
    assert_ne!(a.nodes, b.nodes);
    assert_eq!(a.meshes, b.meshes);
    assert_eq!(builder.packed_rebuilt, 0);
    r.nodes.get_mut("piece").unwrap().parent = Some("copy".into());
    assert!(builder.build(&r).is_err());
    Ok(())
}
