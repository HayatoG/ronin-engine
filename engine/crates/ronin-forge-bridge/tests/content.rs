use anyhow::Result;
use ronin_asset::{AssetBundle, Material, pbr::AlphaMode};
use ronin_forge_bridge::{prepare_input, same_content};
use serde_json::Value;
use std::{fs, path::Path};

#[test]
fn courtyard_sources_match_all_runtime_fields() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
    let manifest: Value = serde_json::from_slice(&fs::read(root.join("assets/manifest.json"))?)?;
    let assets = manifest["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 10);
    for entry in assets {
        let file = |key: &str| root.join(entry[key].as_str().unwrap());
        let source = prepare_input(&file("source"), entry["profile"].as_str().unwrap())?;
        let runtime = ronin_asset_io::load(&fs::read(file("glb"))?, &fs::read(file("manifest"))?)?;
        assert!(same_content(&source, &runtime), "{}", entry["id"]);
        assert!(same_content(&runtime, &source));
        let mut changed = runtime.clone();
        changed.lods.pop();
        assert!(!same_content(&source, &changed));
        let mut changed = runtime;
        changed.colliders.pop();
        assert!(!same_content(&source, &changed));
    }
    Ok(())
}

#[test]
fn unchanged_revision_does_not_hide_loss_of_base_color_or_surface_data() -> Result<()> {
    let source = ronin_forge_bridge::native("chest")?;
    let mut runtime = ronin_forge_bridge::runtime("chest")?;
    assert_eq!(source.revision, runtime.revision);
    let material = runtime.materials[0].clone();
    assert_ne!(material.base_color, [1.; 4]);
    runtime.materials[0].base_color = [1.; 4];
    assert!(!same_content(&source, &runtime));
    runtime.materials[0] = material.clone();
    runtime.materials[0].surface.double_sided = !material.surface.double_sided;
    assert!(!same_content(&source, &runtime));
    runtime.materials[0] = material;
    runtime.materials[0].roughness *= 0.5;
    assert!(!same_content(&source, &runtime));
    Ok(())
}

#[test]
fn auto_alpha_matches_only_the_corresponding_explicit_mode() {
    for (alpha, explicit) in [(1., AlphaMode::Opaque), (0.5, AlphaMode::Blend)] {
        let auto = AssetBundle {
            materials: vec![Material {
                base_color: [0.1, 0.2, 0.3, alpha],
                ..Default::default()
            }],
            ..Default::default()
        };
        for mode in [AlphaMode::Blend, AlphaMode::Opaque, AlphaMode::Mask] {
            let mut encoded = auto.clone();
            encoded.materials[0].surface.alpha_mode = mode;
            assert_eq!(same_content(&auto, &encoded), mode == explicit);
            assert_eq!(same_content(&encoded, &auto), mode == explicit);
        }
        assert_eq!(auto.materials[0].surface.alpha_mode, AlphaMode::Auto);
    }
}
