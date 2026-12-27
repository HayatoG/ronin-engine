use anyhow::Result;
use ronin_document::ForgeDocument;
use serde_json::{Value, json};

fn source() -> (String, Value) {
    let doc = json!({
        "nodes":[{"name":"Helmet","mesh":0},{"name":"Helmet","mesh":0}],
        "meshes":[{"primitives":[{"targets":[{},{}]},{}]},{"primitives":[{"targets":[{}]}]}],
        "skins":[{}],"samplers":[{}],"textures":[{}],"images":[{}],"materials":[{}],
        "animations":[{"channels":[{},{}],"samplers":[{}]},{"channels":[{}],"samplers":[{}]}]
    });
    (
        blake3::hash(doc.to_string().as_bytes())
            .to_hex()
            .to_string(),
        doc,
    )
}

#[test]
fn import_recovers_nested_resources_and_distinct_namesakes() -> Result<()> {
    let (hash, json) = source();
    let doc = ForgeDocument::new(&hash, &json)?;
    assert_eq!(doc.generation, 0);
    assert_eq!(doc.ids["/nodes/1"], format!("node_{hash}_1"));
    assert_ne!(doc.ids["/nodes/1"], doc.ids["/nodes/0"]);
    assert_eq!(
        doc.ids["/meshes/1/primitives/0"],
        format!("primitive_{hash}_2")
    );
    assert_eq!(
        doc.ids["/meshes/1/primitives/0/targets/0"],
        format!("morph_{hash}_2")
    );
    assert_eq!(
        doc.ids["/animations/1/channels/0"],
        format!("channel_{hash}_2")
    );
    assert_ne!(doc.ids["/animations/0/samplers/0"], doc.ids["/samplers/0"]);
    let unpacked = ForgeDocument::decode(&serde_json::to_vec(&doc)?)?;
    unpacked.validate_source(&hash, &json)?;
    assert_eq!(doc, unpacked);
    assert_eq!(doc, ForgeDocument::new(&hash, &json)?);
    Ok(())
}

#[test]
fn reject_incorrect_source_ids_paths_and_versions() -> Result<()> {
    let (hash, json) = source();
    assert!(ForgeDocument::new("../escaped", &json).is_err());
    let mut doc = ForgeDocument::new(&hash, &json)?;
    assert!(doc.validate_source(&"0".repeat(64), &json).is_err());
    let mut bytes = serde_json::to_value(&doc)?;
    bytes["schema_version"] = json!(2);
    assert!(ForgeDocument::decode(&serde_json::to_vec(&bytes)?).is_err());
    bytes["schema_version"] = json!(1);
    bytes["source_path"] = json!("../arbitrary.glb");
    assert!(ForgeDocument::decode(&serde_json::to_vec(&bytes)?).is_err());
    doc.ids.remove("/nodes/0");
    assert!(doc.validate_source(&hash, &json).is_err());
    Ok(())
}

#[test]
fn v0_migrates_in_memory_without_losing_fields() -> Result<()> {
    let (hash, json) = source();
    let doc = ForgeDocument::new(&hash, &json)?;
    let mut old =
        json!({"schema_version":0,"source_hash":hash,"source_path":doc.source_path,"ids":doc.ids});
    let bytes = serde_json::to_vec(&old)?;
    let current = ForgeDocument::decode(&bytes)?;
    assert_eq!(current, doc);
    current.validate_source(&hash, &json)?;
    assert_eq!(bytes, serde_json::to_vec(&old)?);
    old["operations"] = json!([{"op":"unrecognized"}]);
    assert!(ForgeDocument::decode(&serde_json::to_vec(&old)?).is_err());
    Ok(())
}

#[test]
fn generation_persists_and_undo_never_reuses_initial_revision() -> Result<()> {
    let (hash, json) = source();
    let mut doc = ForgeDocument::new(&hash, &json)?;
    let first = doc.revision.clone();
    doc.undo.push(vec![]);
    doc.operations.push(
        json!({"op":"node.scale_local","target":doc.ids["/nodes/0"],"factor":[1.15,1.15,1.15]}),
    );
    assert!(ForgeDocument::decode(&serde_json::to_vec(&doc)?).is_err());
    doc.advance_revision()?;
    assert_eq!(doc.parent_revision.as_ref(), Some(&first));
    let mut restored = ForgeDocument::decode(&serde_json::to_vec(&doc)?)?;
    restored.validate_source(&hash, &json)?;
    restored.redo.push(std::mem::take(&mut restored.operations));
    restored.operations = restored.undo.pop().unwrap();
    restored.advance_revision()?;
    assert_eq!(restored.generation, 2);
    assert_ne!(restored.revision, first);
    assert_ne!(restored.revision, doc.revision);
    restored.validate_source(&hash, &json)?;
    restored.redo.clear();
    assert!(restored.validate_source(&hash, &json).is_err());
    Ok(())
}

#[test]
fn schema_exposes_versioned_contract() {
    let schema = schemars::schema_for!(ForgeDocument).to_value();
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["schema_version"]["minimum"], 1);
    assert_eq!(schema["properties"]["schema_version"]["maximum"], 1);
    assert_eq!(
        schema["properties"]["ids"]["additionalProperties"]["type"],
        "string"
    );
}
