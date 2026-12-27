//! CPU projection of one committed world. A frame owns its draw buffers and
//! materials independently of subsequent scene edits or camera changes.
pub(crate) mod geometry;

use super::{Batch, Camera, Frame, Geometry, Instance, Vertex};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_asset::{AssetBundle, Bounds, Material, Node, pbr::AlphaMode};
use ronin_assets::PreparedAsset;
use ronin_core::EntityId;
use ronin_game::Game;
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

#[derive(Default)]
pub struct Extractor {
    geometry_builds: u64,
    ids: BTreeMap<u32, String>,
    assets: BTreeMap<String, Cached>,
    pool: BTreeMap<String, Arc<Geometry>>,
}

#[derive(Default)]
struct Cached {
    source: Weak<AssetBundle>,
    material: BTreeMap<Option<usize>, (Arc<Material>, u32)>,
    rigid: BTreeMap<(usize, usize), Arc<Geometry>>,
}

impl Cached {
    fn material(
        &mut self,
        bundle: &AssetBundle,
        index: Option<usize>,
    ) -> Result<(Arc<Material>, u32)> {
        if let Some(found) = self.material.get(&index) {
            return Ok(found.clone());
        }
        let mut data = match index {
            Some(i) => bundle
                .materials
                .get(i)
                .context("E_REFERENCE: material")?
                .clone(),
            None => Material::default(),
        };
        if data.surface.alpha_mode == AlphaMode::Auto {
            data.surface.alpha_mode = if data.base_color[3] < 1. {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            };
        }
        let uv = data.surface.slots().next().map_or(0, |slot| slot.tex_coord);
        ensure!(
            data.surface.slots().all(|slot| slot.tex_coord == uv),
            "E_UNSUPPORTED: simultaneous texture coordinate sets require multiple vertex UV streams"
        );
        let entry = (Arc::new(data), uv);
        self.material.insert(index, entry.clone());
        Ok(entry)
    }
}

/// Keep identity stable across culling, edits and independent captures. Resolve
/// collisions in the 24-bit PNG ID range without ever allocating background 0.
fn object_id(ids: &mut BTreeMap<u32, String>, name: &str) -> Result<u32> {
    let hash = blake3::hash(name.as_bytes());
    let bytes = hash.as_bytes();
    let mut key = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]).max(1);
    for _ in 0..0x00ff_ffff {
        match ids.get(&key) {
            None => {
                ids.insert(key, name.into());
                return Ok(key);
            }
            Some(old) if old == name => return Ok(key),
            _ => key = key % 0x00ff_ffff + 1,
        }
    }
    anyhow::bail!("E_LIMIT: exhausted RGB object identifiers")
}

fn intern(pool: &mut BTreeMap<String, Arc<Geometry>>, data: Geometry) -> Arc<Geometry> {
    pool.entry(data.key.clone())
        .or_insert_with(|| Arc::new(data))
        .clone()
}

/// Conservative support-plane test in local space. WGPU uses z in [0,w].
fn outside(mvp: Mat4, bounds: Bounds) -> bool {
    let min = Vec3::from_array(bounds.min);
    let max = Vec3::from_array(bounds.max);
    let center = (min * 0.5 + max * 0.5).extend(1.);
    let extent = max * 0.5 - min * 0.5;
    let [x, y, z, w] = [0, 1, 2, 3].map(|i| mvp.row(i));
    [w + x, w - x, w + y, w - y, z, w - z].into_iter().any(|p| {
        let radius = p.truncate().abs().dot(extent);
        p.dot(center) + radius < -1e-5
    })
}

use ronin_animation::Pose;

fn sample(game: &Game, id: &EntityId, asset: &PreparedAsset) -> Result<Option<Pose>> {
    if let Some((clip, start)) = game.state.clips.get(&id.0)
        && !matches!(id.0.as_str(), "reward_chest" | "gate_frame")
    {
        let bundle = &asset.bundle;
        let index = bundle
            .clips
            .iter()
            .position(|v| v.id == *clip)
            .context("E_CLIP")?;
        let t = game.tick().saturating_sub(*start) as f32 / game.project.tick_hz as f32;
        let phase = (t / bundle.clips[index].duration().max(0.0001)).min(1.);
        return Ok(Some(Pose::sample(bundle, index, phase)?));
    }
    let Some(anim) = game.world().entity(id)?.components.get("Animator") else {
        return Ok(None);
    };
    let bundle = &asset.bundle;
    let index = bundle
        .clips
        .iter()
        .position(|clip| anim["clip"] == clip.id)
        .with_context(|| format!("E_REFERENCE: animation on {id}"))?;
    if id.0 == "player" && anim["clip"] == "idle" && bundle.clips.iter().any(|c| c.id == "walk") {
        return Ok(Some(game.state.locomotion.pose(bundle, game.tick())?));
    }
    let duration = bundle.clips[index].duration();
    let phase = match id.0.as_str() {
        "gate_frame" => game.state.gate_phase(),
        "reward_chest" => game.state.lid_phase(),
        _ if anim["autoplay"] == true && duration > 0. => {
            ((game.tick() as f64 / f64::from(game.project.tick_hz)) % f64::from(duration)) as f32
                / duration
        }
        _ => return Ok(None),
    };
    Ok(Some(Pose::sample(bundle, index, phase)?))
}

fn sunlight(game: &Game) -> Result<Vec3> {
    let sources = game.world().query("Light")?;
    let Some(id) = sources
        .iter()
        .find(|id| id.0 == "sun")
        .or_else(|| sources.first())
    else {
        return Ok(Vec3::new(1., 0.95, 0.86) * 1.25);
    };
    let light = game.world().component(id, "Light")?;
    let color: [f32; 3] = serde_json::from_value(light["color"].clone())?;
    let intensity = light["intensity"].as_f64().context("E_LIGHT: intensity")? as f32;
    Ok(Vec3::from_array(color) * intensity)
}

impl Extractor {
    /// Actual conversions of source primitives to render buffers, including posed data.
    pub fn geometry_builds(&self) -> u64 {
        self.geometry_builds
    }
    pub fn extract(&mut self, game: &Game, camera: Camera) -> Result<Frame> {
        ensure!(
            camera.view_proj.is_finite() && camera.eye.is_finite() && camera.target.is_finite(),
            "E_CAMERA: non-finite camera"
        );
        let mut frame = Frame {
            tick: game.tick(),
            camera,
            ids: BTreeMap::new(),
            batches: vec![],
            culled: 0,
            overlay: None,
            shadows: true,
            sun: Vec3::new(-0.45, 0.85, 0.6).normalize(),
            light_color: sunlight(game)?,
        };
        // A logical asset can be replaced even when its revision string is
        // unchanged. Only reuse primitive lookups for the same immutable Arc.
        self.assets.retain(|name, cache| {
            game.project
                .assets
                .get(name)
                .is_some_and(|a| cache.source.ptr_eq(&Arc::downgrade(&a.bundle)))
        });
        let mut groups = BTreeMap::new();
        let world = game.world();
        for id in world.query("Renderable")? {
            let logical = world.component(&id, "Renderable")?["asset"]
                .as_str()
                .context("E_REFERENCE: Renderable.asset")?;
            let asset = game
                .project
                .assets
                .get(logical)
                .with_context(|| format!("E_REFERENCE: {logical}"))?;
            let bundle = &asset.bundle;
            let cache = self
                .assets
                .entry(logical.to_owned())
                .or_insert_with(|| Cached {
                    source: Arc::downgrade(bundle),
                    ..Cached::default()
                });
            let number = object_id(&mut self.ids, &id.0)?;
            frame.ids.insert(number, id.0.clone());
            let instance = world.global(&id)?;
            let pose = sample(game, &id, asset)?;
            let (nodes, matrices) = match &pose {
                Some(p) => (&p.nodes, &p.matrices),
                None => (&bundle.nodes, &asset.cpu.rest_world),
            };
            for (node, n) in nodes.iter().enumerate() {
                let Some(mesh) = n.mesh else {
                    continue;
                };
                let model = if n.skin.is_some() {
                    instance
                } else {
                    instance * Mat4::from_cols_array(&matrices[node])
                };
                let mvp = camera.view_proj * model;
                ensure!(
                    mvp.is_finite() && model.determinant() != 0.,
                    "E_TRANSFORM: invalid instance {id}/{}",
                    n.id
                );
                let draws = &asset.cpu.buffer(mesh, 0)?.draws;
                for (primitive, p) in asset.cpu_mesh(mesh, 0)?.primitives.iter().enumerate() {
                    let dynamic = n.skin.is_some() || !p.morphs.is_empty();
                    if !dynamic && outside(mvp, draws[primitive].bounds) {
                        frame.culled += 1;
                        continue;
                    }
                    let (material, uv) = cache.material(bundle, p.material)?;
                    let geometry = if dynamic {
                        let pose = geometry::Deform {
                            bundle,
                            nodes,
                            matrices,
                            node,
                            primitive,
                        };
                        self.geometry_builds += 1;
                        let data = geometry::build(p, uv, Some(pose))?;
                        if outside(mvp, geometry::bounds(&data)) {
                            frame.culled += 1;
                            continue;
                        }
                        intern(&mut self.pool, data)
                    } else if let Some(geometry) = cache.rigid.get(&(mesh, primitive)) {
                        geometry.clone()
                    } else {
                        self.geometry_builds += 1;
                        let geometry = intern(&mut self.pool, geometry::build(p, uv, None)?);
                        cache.rigid.insert((mesh, primitive), geometry.clone());
                        geometry
                    };
                    let group = (logical, p.material, geometry.key.clone());
                    let batch = groups.entry(group).or_insert_with(|| {
                        let index = frame.batches.len();
                        frame.batches.push(Batch {
                            geometry,
                            material,
                            instances: vec![],
                        });
                        index
                    });
                    frame.batches[*batch]
                        .instances
                        .push(Instance { model, id: number });
                }
            }
        }
        // Posed buffers survive through the frames that own them. Retire old
        // poses once neither a live frame nor a primitive lookup needs them.
        self.pool.retain(|_, g| Arc::strong_count(g) > 1);
        Ok(frame)
    }
}

#[cfg(test)]
mod tests;
