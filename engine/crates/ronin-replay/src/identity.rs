use anyhow::{Context, Result};
use ronin_core::digest;
use ronin_game::Game;
use ronin_project::read_local;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

/// Replay facts only. No absolute paths, executable script bodies or device data.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Header {
    engine_version: String,
    build_hash: String,
    platform: String,
    profile: String,
    project_id: String,
    project_revision: String,
    scene: String,
    scene_revision: String,
    seed: u64,
    tick_hz: u32,
    origin_digest: String,
    config_hash: String,
    input_map: Value,
    input_hash: String,
    controller: Value,
    controller_hash: String,
    language: String,
    sdk_major: u32,
    sdk_hash: Option<String>,
    source_hash: String,
    script_hash: String,
    assets: BTreeMap<String, String>,
    assets_hash: String,
}

fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

pub(super) fn header(root: &Path, game: &Game) -> Result<Value> {
    let project = &game.project;
    let input_map = if root.join("input/actions.json").try_exists()? {
        serde_json::from_slice(&read_local(root, "input/actions.json", 16 << 20)?)
            .context("E_REPLAY: invalid input map")?
    } else {
        Value::Null
    };
    let controller = json!({"height_m":1.8,"radius_m":0.35,"margin_m":0.02,"step_height_m":0.25,
        "max_slope_deg":45,"speed_m_s":3.0,"look_radians_per_unit":0.003});
    let assets = project
        .assets
        .iter()
        .map(|(id, a)| (id.clone(), a.revision.to_string()))
        .collect();
    let (source_hash, script_hash, sdk_hash) = match &project.program {
        Some(p) => (
            p.source_hash.clone(),
            p.hash.clone(),
            Some(p.sdk_hash.clone()),
        ),
        None => {
            let source = hash(&read_local(root, &project.entry, 16 << 20)?);
            (source.clone(), source, None)
        }
    };
    Ok(serde_json::to_value(Header {
        engine_version: env!("CARGO_PKG_VERSION").into(),
        build_hash: env!("RONIN_BUILD_HASH").into(),
        platform: env!("RONIN_TARGET").into(),
        profile: env!("RONIN_PROFILE").into(),
        project_id: project.id.clone(),
        project_revision: project.revision.clone(),
        scene: game.scene.clone(),
        scene_revision: game.scene_revision.clone(),
        seed: game.seed,
        tick_hz: project.tick_hz,
        origin_digest: game.sim.digest().to_owned(),
        config_hash: hash(&read_local(root, "ronin.toml", 1 << 20)?),
        input_hash: digest(&input_map)?,
        input_map,
        controller_hash: digest(&controller)?,
        controller,
        language: project.language.clone(),
        sdk_major: project.sdk_major,
        sdk_hash,
        source_hash,
        script_hash,
        assets_hash: digest(&(&project.manifest, &assets))?,
        assets,
    })?)
}
