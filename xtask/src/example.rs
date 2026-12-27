use anyhow::{Result, ensure};
use serde_json::json;
pub fn example() -> Result<()> {
    let inputs = ronin_fixtures::generate()?;
    let source = ronin_forge::SourceAsset::parse(inputs["hero.glb"].as_slice())?;
    let doc = ronin_document::ForgeDocument::new(source.hash(), source.json())?;
    let inspection = source.inspect()?;
    let targets: Vec<_> = inspection["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["eligible"] == true && n["name"] == "Helmet")
        .collect();
    ensure!(targets.len() == 1, "ambiguous target");
    let batch = json!({"schema_version":1,"policy":"strict","expected_revision":doc.revision,
        "operations":[{"op":"node.scale_local","target":targets[0]["id"],"factor":[1.15,1.15,1.15],"pivot":"local_origin","scope":"instance"}]});
    std::fs::create_dir_all("examples/helmet")?;
    std::fs::write(
        "examples/helmet/scale.json",
        serde_json::to_string_pretty(&batch)? + "\n",
    )?;
    Ok(())
}
