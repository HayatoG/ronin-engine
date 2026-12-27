//! Deterministic game preparation. The primary meshes and node graph are immutable.
pub mod collision;
pub mod lod;
use anyhow::{Context, Result, ensure};
use ronin_asset::{AssetBundle, Level, Mesh};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BakeProfile {
    pub name: String,
    pub max_triangles: usize,
    pub max_materials: usize,
    pub max_image_dimension: u32,
    pub max_influences: usize,
    pub max_error_m: f32,
    pub max_silhouette: f32,
    pub supports_clips: bool,
    pub supports_morphs: bool,
    pub supports_skins: bool,
    pub ratios: Vec<f32>,
    pub collider: String,
    #[serde(default)]
    pub protected_edges: BTreeMap<String, Vec<(usize, u32, u32)>>,
}
impl BakeProfile {
    pub fn named(name: &str) -> Result<Self> {
        let character = name == "game-character";
        ensure!(
            character || name == "game-static",
            "E_PROFILE: game-static or game-character"
        );
        Ok(Self {
            name: name.into(),
            max_triangles: 5_000_000,
            max_materials: 256,
            max_image_dimension: 8192,
            max_influences: 8,
            max_error_m: 0.002,
            max_silhouette: 0.03,
            supports_clips: true,
            supports_skins: character,
            supports_morphs: character,
            ratios: vec![1., 0.5, 0.25],
            collider: "box".into(),
            protected_edges: BTreeMap::new(),
        })
    }
    fn preflight(&self, b: &AssetBundle) -> Result<()> {
        b.validate()?;
        let character = Self::named(&self.name)?.supports_skins;
        ensure!(
            !b.revision.is_empty()
                && !b.meshes.is_empty()
                && b.nodes.iter().any(|n| n.mesh.is_some()),
            "E_PROFILE: empty asset"
        );
        ensure!(
            (1..=8).contains(&self.ratios.len())
                && self.ratios[0] == 1.
                && self.ratios.windows(2).all(|p| p[0] > p[1] && p[1] > 0.)
                && self.max_error_m.is_finite()
                && self.max_error_m >= 0.
                && (0.0..=1.0).contains(&self.max_silhouette),
            "E_PROFILE: LOD settings"
        );
        ensure!(
            b.meshes.iter().map(Mesh::triangles).sum::<usize>() <= self.max_triangles
                && b.materials.len() <= self.max_materials,
            "E_LIMIT: profile geometry or materials"
        );
        ensure!(
            b.clips.is_empty() || self.supports_clips,
            "E_PROFILE: clips not supported"
        );
        ensure!(
            b.skins.is_empty() || (character && self.supports_skins),
            "E_PROFILE: skins not supported"
        );
        ensure!(
            self.protected_edges
                .keys()
                .all(|k| b.meshes.iter().any(|m| &m.id == k)),
            "E_REFERENCE: protected mesh"
        );
        for mesh in &b.meshes {
            if let Some(edges) = self.protected_edges.get(&mesh.id) {
                for &(part, a, z) in edges {
                    let p = mesh
                        .primitives
                        .get(part)
                        .context("E_REFERENCE: protected primitive")?;
                    ensure!(
                        a != z
                            && (a as usize) < p.positions.len()
                            && (z as usize) < p.positions.len(),
                        "E_REFERENCE: protected edge"
                    );
                }
            }
            for p in &mesh.primitives {
                ensure!(
                    p.morphs.is_empty() || (character && self.supports_morphs),
                    "E_PROFILE: morphs not supported"
                );
                if !p.influences.is_empty() {
                    ensure!(
                        character && self.supports_skins,
                        "E_PROFILE: skin not supported"
                    );
                    for i in 0..p.positions.len() {
                        ensure!(
                            p.influences
                                .iter()
                                .map(|s| s.weights[i].iter().filter(|&&w| w > 0.).count())
                                .sum::<usize>()
                                <= self.max_influences,
                            "E_LIMIT: influences per vertex"
                        );
                    }
                }
            }
        }
        let mut images = BTreeSet::new();
        let mut remaining = 512u64 << 20;
        for slot in b.materials.iter().flat_map(|m| m.surface.slots()) {
            let bytes = &slot.image.bytes;
            if images.insert((bytes.as_ptr(), bytes.len())) {
                let (w, h) = image::ImageReader::new(Cursor::new(bytes.as_ref()))
                    .with_guessed_format()?
                    .into_dimensions()?;
                ensure!(
                    w.max(h) <= self.max_image_dimension.min(8192),
                    "E_LIMIT: texture dimension"
                );
                remaining = remaining
                    .checked_sub(u64::from(w) * u64::from(h) * 4)
                    .context("E_LIMIT: texture budget")?;
            }
        }
        Ok(())
    }
}

/// The callback can cancel before the next mesh or analysis step. No output
/// becomes visible before the caller completes an independent validation.
pub fn prepare(
    mut b: AssetBundle,
    profile: &BakeProfile,
    check: impl Fn() -> Result<()>,
) -> Result<(AssetBundle, Value)> {
    profile.preflight(&b)?;
    check()?;
    b.lods.clear();
    b.diagnostics.clear();
    let mut reports = vec![];
    for (index, base) in b.meshes.iter().enumerate() {
        let edges = profile
            .protected_edges
            .get(&base.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for (i, &ratio) in profile.ratios.iter().enumerate() {
            check()?;
            let mut geometry = None;
            let metrics = if i == 0 || base.deformable() {
                json!({"actual_triangles":base.triangles(),"stop_reason":if i==0{"base"}else{"protected_deformation"}})
            } else {
                let (mut reduced, report) = lod::simplify(
                    base,
                    ratio,
                    profile.max_error_m,
                    profile.max_silhouette,
                    edges,
                )?;
                if reduced.triangles() < base.triangles() {
                    reduced.id.clone_from(&base.id);
                    geometry = Some(reduced);
                }
                report
            };
            let triangles = geometry.as_ref().unwrap_or(base).triangles();
            b.lods.push(Level {
                mesh: index,
                level: i as u8,
                ratio,
                triangles,
                geometry,
            });
            reports
                .push(json!({"mesh":base.id,"level":i,"requested_ratio":ratio,"metrics":metrics}));
        }
        if base.deformable() {
            b.diagnostics.push(format!(
                "{}: base retained for all LODs and rest-space collision only",
                base.id
            ));
        }
    }
    check()?;
    b.colliders = collision::generate(&b, &profile.collider)?;
    let corridor = if ["gate", "pillar_left", "pillar_right", "lintel"]
        .iter()
        .all(|s| b.nodes.iter().any(|n| n.id == *s))
        && b.clips.iter().any(|c| c.id == "open")
    {
        Some(collision::corridor(&b, 0.35, 1.8, 0.02)?)
    } else {
        None
    };
    b.validate()?;
    let metrics = json!({"meshes":b.meshes.len(),"instances":b.nodes.iter().filter(|n|n.mesh.is_some()).count(),
        "triangles":b.meshes.iter().map(Mesh::triangles).sum::<usize>(),"colliders":b.colliders.len(),
        "clips":b.clips.len(),"corridor":corridor});
    let report = json!({"schema_version":1,"revision":b.revision,"profile":profile,"metrics":metrics,"diagnostics":b.diagnostics,
        "levels":reports,"estimate":true,"space":"right-handed, +Y up, metres, local TRS"});
    Ok((b, report))
}
