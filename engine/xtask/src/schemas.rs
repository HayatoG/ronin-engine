use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

fn definitions() -> BTreeMap<String, Value> {
    let mut table = ronin_project::schemas();
    table.insert(
        "distribution.v1".into(),
        ronin_project::distribution::schema(),
    );
    table.insert("job.v1".into(), ronin_agent::jobs::schema());
    table.insert(
        "tools.v1".into(),
        ronin_agent::catalog::schema("tools").unwrap(),
    );
    table.insert(
        "replay.v1".into(),
        ronin_agent::catalog::schema("replay").unwrap(),
    );
    table.insert("batch.v1".into(), ronin_authoring::schema());
    table.insert(
        "scenario.v1".into(),
        json!(schemars::schema_for!(ronin_testkit::Scenario)),
    );
    table.extend(ronin_scene::schemas());
    // The previous major is a frozen release artifact.
    table.insert(
        "sdk.v1".into(),
        serde_json::from_str(include_str!("../../schemas/sdk.v1.json")).unwrap(),
    );
    table.insert("sdk.v2".into(), ronin_sdk::schema());
    table.insert(
        "input.v1".into(),
        json!(schemars::schema_for!(ronin_core::InputFrame)),
    );
    table
}
pub fn run(write: bool) -> Result<Value> {
    let dir = Path::new("schemas");
    if write {
        fs::create_dir_all(dir)?;
    }
    let mut output = BTreeMap::new();
    for (name, schema) in definitions() {
        let entry = format!("{name}.json");
        let path = dir.join(&entry);
        ensure!(
            schema["$schema"].is_string(),
            "E_SCHEMA: unknown dialect {name}"
        );
        let mut bytes = serde_json::to_vec_pretty(&schema)?;
        bytes.push(b'\n');
        if write {
            fs::write(&path, &bytes)?;
        }
        ensure!(
            fs::read(&path)? == bytes,
            "E_SCHEMA: stale {entry}, run cargo xtask schemas"
        );
        output.insert(entry, blake3::hash(&bytes).to_hex().to_string());
    }
    for (name, data) in [
        ("sdk/sdk.d.ts", ronin_sdk::DECLARATIONS),
        ("examples/lanterns/sdk.d.ts", ronin_sdk::DECLARATIONS),
        ("sdk/index.ts", ronin_sdk::SDK),
        ("sdk/example.ts", ronin_sdk::EXAMPLE),
        ("sdk/README.md", ronin_sdk::GUIDE),
    ] {
        if write {
            fs::create_dir_all("sdk")?;
            fs::write(name, data)?;
        }
        ensure!(fs::read_to_string(name)? == data, "E_SCHEMA: stale {name}");
        output.insert(
            name.into(),
            blake3::hash(data.as_bytes()).to_hex().to_string(),
        );
    }
    if !write {
        for file in fs::read_dir(dir)? {
            let name = file?.file_name().to_string_lossy().into_owned();
            ensure!(
                !name.ends_with(".json") || output.contains_key(&name),
                "E_SCHEMA: unexpected {name}"
            );
        }
        crate::cargo::integration("ronin-cli", "projects")?;
    }
    Ok(json!({"ok":true,"schemas":output}))
}
