use anyhow::Result;
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
use ronin_forge::SourceAsset;
use ronin_forge::bake::obj;
use std::{fs, path::Path};

#[test]
fn static_obj_resolves_two_instances_and_rejects_animated_models() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("plate.obj");
    assert!(obj(Path::new("../../examples/chest/chest.forge.json"), &out).is_err());
    assert!(!out.exists());
    let result = obj(Path::new("../../examples/plate/plate.forge.json"), &out)?;
    let text = fs::read_to_string(&out)?;
    let count = |prefix: &str| text.lines().filter(|l| l.starts_with(prefix)).count();
    assert_eq!(count("o "), 2);
    assert_eq!(
        count("f ") as u64,
        result["metrics"]["triangles"].as_u64().unwrap()
    );
    assert!(count("v ") > 0);
    let lengths = [count("v "), count("vt "), count("vn ")];
    for f in text.lines().filter_map(|l| l.strip_prefix("f ")) {
        assert_eq!(f.split_whitespace().count(), 3);
        for c in f.split_whitespace() {
            for (k, word) in c.split('/').enumerate() {
                assert!((1..=lengths[k]).contains(&word.parse()?));
            }
        }
    }
    assert!(obj(Path::new("../../examples/plate/plate.forge.json"), &out).is_err());
    Ok(())
}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
#[test]
fn gltf_with_local_buffer_survives_relocation_after_import() -> Result<()> {
    use serde_json::json;
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("herói.gltf");
    let raw = ronin_fixtures::generate()?.remove("hero.glb").unwrap();
    let (mut doc, glb) = ronin_gltf::borrowed(&raw)?;
    let bin = temp.path().join("dados com espaço.bin");
    let n = doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize;
    fs::write(&bin, &glb.bin[..n])?;
    doc["buffers"][0]["uri"] = json!("dados%20com%20espa%C3%A7o.bin");
    fs::write(&file, serde_json::to_vec(&doc)?)?;
    let project = temp.path().join("hero.forge.json");
    assert_eq!(SourceAsset::open(&file)?.bytes(), raw);
    let result = ronin_forge::import(&file, &project)?;
    assert_eq!(result["preserved"][0], "packed_glb");
    fs::remove_file(&bin)?;
    let out = temp.path().join("restored.glb");
    ronin_forge::export(&project, "exact", &out)?;
    assert_eq!(fs::read(&out)?, raw);
    assert!(SourceAsset::open(&file).is_err());
    Ok(())
}
