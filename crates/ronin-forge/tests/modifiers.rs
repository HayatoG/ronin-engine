use anyhow::Result;
use ronin_document::recipe::{Modifier, Selection};
use ronin_forge::model::{Builder, recipe, select};
use std::path::Path;

#[test]
fn edits_are_instance_scoped_and_checked_before_commit() -> Result<()> {
    let mut r = recipe(Path::new("../../examples/plate/plate.forge.json"))?;
    let query = Selection::Normal {
        axis: [0., 1., 0.],
        cos_min: 0.99,
    };
    let report = select(&r, "plate", &query)?;
    assert_eq!(report["count"], 1);
    let area = report["area_m2"].as_f64().unwrap();
    assert!(area > 0. && area < 1.4 * 0.9);
    let mut builder = Builder::default();
    let edited = builder.build(&r)?;
    let lookup = |part: &str| {
        edited
            .nodes
            .iter()
            .find(|n| n.id == part)
            .unwrap()
            .mesh
            .unwrap()
    };
    let original = &edited.meshes[lookup("copy")];
    assert_eq!(original.primitives[0].indices.len(), 36);
    let altered = &edited.meshes[lookup("plate")];
    assert_eq!(altered.primitives.len(), 2);
    ronin_gltf::encode(&edited)?;
    let mut bad = r.clone();
    bad.modifiers
        .get_mut("plate")
        .unwrap()
        .push(Modifier::Inset {
            selection: query,
            expected: 999,
            distance: 0.01,
        });
    assert!(builder.build(&bad).is_err());
    assert_eq!(builder.build(&r)?, edited);
    r.modifiers.clear();
    assert_eq!(builder.build(&r)?.meshes.len(), 1);
    Ok(())
}

#[test]
fn selection_uses_original_identity_and_rejects_ambiguous_descendants() -> Result<()> {
    let mut r = recipe(Path::new("../../examples/plate/plate.forge.json"))?;
    let f = Selection::Faces { indices: vec![1] };
    let steps = vec![Modifier::ExtrudeFaces {
        selection: f.clone(),
        expected: 1,
        distance: 0.1,
    }];
    r.modifiers.insert("plate".into(), steps);
    Builder::default().build(&r)?;
    r.modifiers.get_mut("plate").unwrap().push(Modifier::Inset {
        selection: f,
        expected: 1,
        distance: 0.01,
    });
    assert!(
        Builder::default()
            .build(&r)
            .unwrap_err()
            .to_string()
            .contains("E_AMBIGUOUS_SELECTION")
    );
    Ok(())
}
