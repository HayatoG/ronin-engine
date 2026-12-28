use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// JSON Schema for the decoded TOML object and the project asset inventory.
/// Filesystem, cross-reference and integrity checks run in the loader.
pub fn schemas() -> BTreeMap<String, Value> {
    BTreeMap::from([
        ("project.v1".into(), json!(schema_for!(ProjectFile))),
        ("assets.v1".into(), json!(schema_for!(AssetManifest))),
    ])
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectFile {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub routes: BTreeMap<String, SceneRoute>,
    pub project: Header,
    pub simulation: Simulation,
    pub gameplay: Gameplay,
    pub assets: Assets,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<crate::presentation::Presentation>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    #[schemars(regex(pattern = "^[a-zA-Z0-9_-]+$"))]
    pub id: String,
    /// Window and HUD title. Omitting the title preserves existing revisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        length(min = 1, max = 64),
        regex(pattern = r"^[^\u0000-\u001F\u007F-\u009F]+$")
    )]
    pub title: Option<String>,
    #[schemars(regex(pattern = r"\.scene\.json$"))]
    pub entry_scene: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Simulation {
    #[schemars(range(min = 60, max = 60))]
    pub tick_hz: u32,
    pub seed: u64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gameplay {
    #[schemars(regex(pattern = "^(rust|typescript)$"))]
    pub language: String,
    #[schemars(regex(pattern = r"\.(rs|ts)$"))]
    pub entry: String,
    #[schemars(range(min = 1, max = 2))]
    pub sdk_major: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Assets {
    #[schemars(regex(pattern = r"\.json$"))]
    pub manifest: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssetManifest {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub assets: Vec<AssetSpec>,
}

/// A logical input edge selects a route from its owning scene.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneRoute {
    pub from: String,
    pub to: String,
    pub spawn: [f32; 3],
}

/// Paths use slash separators and are relative to the game root.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetSpec {
    #[schemars(regex(pattern = "^[a-zA-Z0-9_-]+$"))]
    pub id: String,
    #[schemars(regex(pattern = r"\.(forge\.json|glb)$"))]
    pub source: String,
    #[schemars(regex(pattern = "^[a-f0-9]{64}$"))]
    pub source_hash: String,
    #[schemars(regex(pattern = "^(game-static|game-character)$"))]
    pub profile: String,
    #[schemars(length(min = 1))]
    pub license: String,
    #[schemars(regex(pattern = r"\.glb$"))]
    pub glb: String,
    #[schemars(regex(pattern = r"\.json$"))]
    pub manifest: String,
}

#[test]
fn absent_title_keeps_legacy_header_serialization() {
    let old = json!({"schema_version":1,"id":"shrine","entry_scene":"scenes/courtyard.scene.json"});
    let parsed: Header = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), old);
}
