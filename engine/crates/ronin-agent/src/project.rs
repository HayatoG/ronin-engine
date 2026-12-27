use anyhow::{Context, Result, ensure};
use ronin_project::Project;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

pub fn create(root: &Path, template: &str) -> Result<Value> {
    ronin_templates::create(root, template)?;
    check(root)
}
pub fn inspect(root: &Path, scene: Option<&str>, entity: Option<&str>) -> Result<Value> {
    let lock = ronin_authoring::journal::Journal::open(root)?;
    let project = ronin_project::load(root)?;
    let mut view = describe(root, &project, scene.unwrap_or(&project.scene), entity)?;
    view["scene_revision"] = view["revision"].clone();
    view["revision"] = json!(lock.revision(&project.revision));
    Ok(view)
}
fn describe(root: &Path, p: &Project, scene: &str, entity: Option<&str>) -> Result<Value> {
    ensure!(safe_id(scene), "E_INPUT: invalid scene name");
    let s = ronin_scene::load(root, scene)?;
    let map = ronin_scene::bindings::map(&s, &p.assets)?;
    let revision = ronin_core::digest(&(&p.revision, scene, &map))?;
    let mut view = json!({"scene":scene,"units":"m","project_id":p.id,"revision":revision,"count":s.world.len(),"migrated":s.migrated});
    if let Some(id) = entity {
        view["entity"] = map
            .get(id)
            .with_context(|| format!("E_ENTITY: {id}"))?
            .clone();
        view["id"] = json!(id);
    } else {
        view["entities"] = map;
    }
    Ok(view)
}
fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
pub fn check(root: &Path) -> Result<Value> {
    let lock = ronin_authoring::journal::Journal::open(root)?;
    crate::scripts::refresh(root, false)?;
    checked(root, &lock)
}
pub fn checked(root: &Path, lock: &ronin_authoring::journal::Journal) -> Result<Value> {
    let p = ronin_project::load(root)?;
    for (id, spec) in &p.manifest {
        let native = ronin_forge_bridge::prepare_input(&root.join(&spec.source), &spec.profile)?;
        let current = &p.assets[id];
        ensure!(
            ronin_forge_bridge::same_content(&native, &current.bundle),
            "E_INTEGRITY: source and bake disagree for {id}"
        );
    }
    let mut migrated = ronin_scene::validate_prefabs(root)?;
    let mut scenes = BTreeMap::new();
    for entry in fs::read_dir(root.join("scenes"))? {
        let e = entry?;
        let name = e
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("E_INPUT: invalid scene path"))?;
        if let Some(id) = name.strip_suffix(".scene.json") {
            ensure!(
                e.file_type()?.is_file() && scenes.len() < 1024,
                "E_LIMIT: scene files"
            );
            let map = describe(root, &p, id, None)?;
            migrated.extend(
                map["migrated"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(String::from)),
            );
            scenes.insert(
                id.to_owned(),
                json!({"entities":map["count"],"revision":map["revision"]}),
            );
        }
    }
    ensure!(scenes.contains_key(&p.scene), "E_REFERENCE: entry scene");
    migrated.sort();
    migrated.dedup();
    ensure!(
        p.language != "typescript" || p.program.is_some(),
        "E_SCRIPT: compile first"
    );
    let revision = lock.revision(&p.revision);
    Ok(
        json!({"revision":revision,"project_id":p.id,"scene":p.scene,"seed":p.seed,"scenes":scenes,"assets":p.assets.len(),"tick_hz":p.tick_hz,"migrated":migrated}),
    )
}
