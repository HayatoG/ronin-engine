use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{fs, path::Path};

pub fn generate(write: bool) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let expected = Path::new("schemas");
    let schemas = [
        (
            "manifest.v1.json",
            schemars::schema_for!(ronin_forge::bake::Manifest),
        ),
        (
            "bake.v1.json",
            schemars::schema_for!(ronin_forge::bake::BakeProfile),
        ),
        (
            "region.v1.json",
            schemars::schema_for!(ronin_forge::character::RegionEdit),
        ),
        ("report.v1.json", schemars::schema_for!(ronin_forge::Report)),
        (
            "recipe-edit.v1.json",
            schemars::schema_for!(ronin_forge::recipe_edit::RecipeBatch),
        ),
        (
            "recipe.v1.json",
            schemars::schema_for!(ronin_forge::model::Recipe),
        ),
        (
            "edit.v1.json",
            schemars::schema_for!(ronin_forge::edit::EditBatch),
        ),
        (
            "forge.v1.json",
            schemars::schema_for!(ronin_document::ForgeDocument),
        ),
    ];
    if write {
        fs::create_dir_all(expected)?;
    }
    for (name, schema) in &schemas {
        let actual = temp.path().join(name);
        let pretty = serde_json::to_string_pretty(schema)? + "\n";
        fs::write(&actual, pretty)?;
        let canonical = expected.join(name);
        if write {
            fs::copy(&actual, &canonical)?;
        }
        ensure!(
            fs::read(actual)?
                == fs::read(canonical).with_context(|| format!("absent schema {name}"))?,
            "outdated schema {name}"
        );
    }
    ensure!(
        fs::read_dir(expected)?.count() == schemas.len(),
        "unregistered schema in schemas"
    );
    println!(
        "{}",
        json!({"ok":true,"contracts":schemas.iter().map(|p|p.0).collect::<Vec<_>>()})
    );
    Ok(())
}
