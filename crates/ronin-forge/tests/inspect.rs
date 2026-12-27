use anyhow::Result;
use ronin_forge::SourceAsset;
use serde_json::Value;

#[test]
fn animated_head_and_second_instance_are_distinct() -> Result<()> {
    let fixtures = ronin_fixtures::generate()?;
    let bytes = &fixtures["hero.glb"];
    let src = SourceAsset::parse(bytes.as_slice())?;
    let report = src.inspect()?;
    let nodes = report["nodes"].as_array().unwrap();
    let find = |name| nodes.iter().find(|node| node["name"] == name).unwrap();
    let helmet = find("Helmet");
    let spare = find("Spare");
    assert_ne!(helmet["id"], spare["id"]);
    assert_eq!(helmet["mesh"], spare["mesh"]);
    assert_eq!(helmet["parent"], find("Head")["index"]);
    assert_eq!(helmet["eligible"], true);
    assert_eq!(find("Body")["eligible"], false);
    assert_eq!(find("Body")["reason"], "E_SKINNED_EDIT_UNSUPPORTED");
    assert_eq!(src.bytes(), bytes);
    assert_eq!(report, SourceAsset::parse(bytes.as_slice())?.inspect()?);
    assert!(SourceAsset::parse(&bytes[..bytes.len() - 1]).is_err());
    assert!(SourceAsset::parse(fixtures["bad-range.glb"].as_slice()).is_err());
    for (file, reason) in [
        ("helmet-merged.glb", "E_SELECTION_REQUIRES_REGION"),
        ("unknown-extension.glb", ""),
    ] {
        let info = SourceAsset::parse(fixtures[file].as_slice())?.inspect()?;
        let parts = info["nodes"].as_array().unwrap();
        if !reason.is_empty() {
            assert!(
                parts
                    .iter()
                    .any(|node| node["name"] == "Body" && node["reason"] == reason)
            );
        } else {
            assert!(
                parts
                    .iter()
                    .all(|node| node["eligible"] == Value::Bool(false))
            );
        }
    }
    Ok(())
}
