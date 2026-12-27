use anyhow::{Context, Result, ensure};
use ronin_project::Project;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

pub fn candidate(root: &Path, before: &Project, next: &mut Project) -> Result<Value> {
    ensure!(
        next.id == before.id && next.script_source_hash == before.script_source_hash,
        "E_SCOPE: unrelated project changes"
    );
    let mut assets = Vec::new();
    for (id, prepared) in &mut next.assets {
        if let Some(old) = before.assets.get(id)
            && old.bundle == prepared.bundle
        {
            *prepared = old.clone();
            continue;
        }
        let spec = &next.manifest[id];
        let native = ronin_forge_bridge::prepare_input(&root.join(&spec.source), &spec.profile)?;
        ensure!(
            ronin_forge_bridge::same_content(&native, &prepared.bundle),
            "E_INTEGRITY: source and runtime differ {id}"
        );
        assets.push(json!({"asset_id":id,"previous":before.assets.get(id).map(|a|&a.revision),
            "revision":prepared.revision,"parts":prepared.bindings.len(),"colliders":prepared.bundle.colliders.len()}));
    }
    ronin_scene::validate_prefabs(root)?;
    let mut scenes = BTreeMap::new();
    for entry in fs::read_dir(root.join("scenes"))? {
        let e = entry?;
        let path = e.file_name();
        let file = path.to_str().context("E_PATH: invalid filename")?;
        if let Some(name) = file.strip_suffix(".scene.json") {
            ensure!(
                e.file_type()?.is_file() && scenes.len() < 1024,
                "E_LIMIT: scene count"
            );
            let scene = ronin_scene::load(root, name)?;
            let map = ronin_scene::bindings::map(&scene, &next.assets)?;
            let level = ronin_game::level::Level::new(&scene.world, &next.assets)?;
            let revision = ronin_core::digest(&(&next.revision, name, &map))?;
            scenes.insert(
                name.to_owned(),
                json!({"revision":revision,"entities":scene.world.len(),
                "clear_width_m":level.width()}),
            );
        }
    }
    ensure!(
        scenes.contains_key(&next.scene),
        "E_REFERENCE: missing entry scene"
    );
    Ok(json!({"assets":assets,"scenes":scenes}))
}
