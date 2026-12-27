use anyhow::Result;
use ronin_forge::{SourceAsset, strict};
use serde_json::Value;
use std::collections::BTreeMap;

fn near(value: &Value, expected: [f32; 3]) {
    let got: [f32; 3] = serde_json::from_value(value.clone()).unwrap();
    assert!(
        got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5),
        "{got:?} {expected:?}"
    );
}

#[test]
fn analytic_helmet_and_protected_body() -> Result<()> {
    let input = ronin_fixtures::generate()?.remove("hero.glb").unwrap();
    let source = SourceAsset::parse(input)?;
    let map = BTreeMap::from([(3, [1.15; 3])]);
    let out = ronin_gltf::rewrite_scales(source.bytes(), &map)?;
    let evidence = strict(&source, &out, &map)?;
    assert_eq!(evidence["metrics"]["sample_count"], 3);
    let (doc, raw) = ronin_gltf::borrowed(&out)?;
    for (index, t) in [0f32, 0.5, 1.].into_iter().enumerate() {
        let (s, c) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
        let sample = &evidence["samples"][index];
        let node = &sample["targets"][0];
        near(&node["pivot"], [0., 1.7, 0.]);
        near(&node["first_vertex"], [0.115 * c, 1.7, -0.115 * s]);
        let pose = ronin_verify::pose(&doc, raw.bin, Some(0), t)?;
        near(
            &serde_json::to_value(pose.vertices[2][0])?,
            [0.1 * c + 0.02 * t * s, 1.6, -0.1 * s + 0.02 * t * c],
        );
        near(
            &serde_json::to_value(pose.vertices[2][1])?,
            [-0.05 * (1. + c), 1.35, 0.05 * s],
        );
        near(&serde_json::to_value(pose.vertices[4][0])?, [0.9, 1.7, 0.]);
    }
    assert!(strict(&source, &out, &BTreeMap::from([(4, [1.15; 3])])).is_err());
    assert!(strict(&source, &out, &BTreeMap::from([(3, [1.14; 3])])).is_err());
    Ok(())
}
