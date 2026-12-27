//! Authoring in memory and transactional publication of a verified runtime pair.
use crate::{Project, SourceAsset, model, storage};
use anyhow::{Result, ensure};
use ronin_asset::AssetBundle;
pub use ronin_asset::Manifest;
pub use ronin_bake::{BakeProfile, collision, lod};
use serde_json::{Value, json};
use std::path::Path;

pub use crate::bake_obj::obj;
pub(crate) fn author(input: &Path) -> Result<AssetBundle> {
    if input
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("glb") || s.eq_ignore_ascii_case("gltf"))
    {
        let source = SourceAsset::open(input)?;
        return ronin_asset_io::decode(source.bytes());
    }
    if crate::is_recipe(input)? {
        return model::Builder::default().build(&model::recipe(input)?);
    }
    let project = Project::open(input)?;
    let mut bundle = ronin_asset_io::decode(project.source.bytes())?;
    for (id, scale) in project.scales()? {
        bundle.nodes[id].scale = scale;
    }
    bundle.revision = project.document.revision;
    bundle.validate()?;
    Ok(bundle)
}

pub fn bake(input: &Path, profile: &BakeProfile) -> Result<AssetBundle> {
    prepare(author(input)?, profile).map(|pair| pair.0)
}

pub fn prepare(bundle: AssetBundle, profile: &BakeProfile) -> Result<(AssetBundle, Value)> {
    ronin_bake::prepare(bundle, profile, crate::check_cancel)
}

// Compare effective settings. glTF has no automatic alpha mode and only
// carries an alpha cutoff for masks.
fn canonical(m: &ronin_asset::Material) -> ronin_asset::Material {
    use ronin_asset::pbr::AlphaMode;
    let mut out = m.clone();
    let s = &mut out.surface;
    if s.alpha_mode == AlphaMode::Auto {
        s.alpha_mode = if m.base_color[3] < 1. {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
    }
    if s.alpha_mode != AlphaMode::Mask {
        s.alpha_cutoff = 0.5;
    }
    if s.normal_texture.is_none() {
        s.normal_scale = 1.;
    }
    if s.occlusion_texture.is_none() {
        s.occlusion_strength = 1.;
    }
    out
}

pub fn publish(input: &Path, profile: &BakeProfile, out: &Path) -> Result<Value> {
    let (bundle, mut report) = prepare(author(input)?, profile)?;
    crate::check_cancel()?;
    let bytes = ronin_gltf::encode(&bundle)?;
    let manifest = ronin_asset_io::encode_manifest(&bundle, &profile.name, &bytes)?;
    let loaded = ronin_asset_io::load(&bytes, &manifest)?;
    ensure!(
        loaded.nodes == bundle.nodes
            && loaded.meshes == bundle.meshes
            && loaded.clips == bundle.clips
            && loaded.skins == bundle.skins
            && loaded.lods == bundle.lods
            && loaded.colliders == bundle.colliders,
        "E_PRESERVATION: runtime data mismatch"
    );
    ensure!(
        loaded.node_bounds()? == bundle.node_bounds()?,
        "E_PRESERVATION: bind pose"
    );
    ensure!(
        loaded
            .materials
            .iter()
            .map(canonical)
            .eq(bundle.materials.iter().map(canonical)),
        "E_PRESERVATION: material or texture mismatch"
    );
    let dir = storage::StageDir::new(out)?;
    report["hash"] = json!(crate::hash(&bytes));
    report["metrics"]["glb_bytes"] = json!(bytes.len());
    report["metrics"]["manifest_bytes"] = json!(manifest.len());
    let files = ["model.glb", "model.ronin.json", "report.json"];
    for (file, data) in files.iter().zip([
        bytes.as_slice(),
        manifest.as_slice(),
        &serde_json::to_vec_pretty(&report)?,
    ]) {
        storage::publish(&dir.path().join(file), data, false)?;
    }
    crate::check_cancel()?;
    dir.commit()?;
    Ok(
        json!({"revision":bundle.revision,"metrics":report["metrics"],"hash":report["hash"],"profile":profile.name,
        "artifacts":files.map(|f|out.join(f)),"preserved":["nodes","clips","instances","bind_pose"]}),
    )
}
