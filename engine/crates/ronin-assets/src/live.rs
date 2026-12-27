//! Simple placements independent of the ECS. The registry owns every active
//! binding. A frame holds its own Arc, even after the registry advances.
use super::*;
use anyhow::Context;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub translation: [f32; 3],
    pub clip: String,
    pub phase: f32,
    pub anchors: Vec<PartId>,
    pub overrides: BTreeMap<PartId, [f32; 4]>,
    pub flags: BTreeMap<String, bool>,
}

#[derive(Clone, Debug)]
pub struct InstanceFrame {
    pub asset: PreparedAsset,
    pub matrices: Vec<glam::Mat4>,
}
impl Placement {
    fn frame(&self, asset: &PreparedAsset) -> Result<InstanceFrame> {
        ensure!(
            self.translation.iter().all(|v| v.is_finite()) && (0.0..=1.0).contains(&self.phase),
            "E_TRANSFORM"
        );
        for k in self.overrides.keys().chain(self.anchors.iter()) {
            ensure!(asset.bindings.contains_key(k), "E_PART_IN_USE {k}");
        }
        let b = &asset.bundle;
        let nodes = if self.clip.is_empty() {
            b.nodes.clone()
        } else {
            let i = b
                .clips
                .iter()
                .position(|c| c.id == self.clip)
                .with_context(|| format!("E_CLIP_IN_USE {}", self.clip))?;
            b.sample(i, self.phase * b.clips[i].duration())?
        };
        let placement = glam::Mat4::from_translation(self.translation.into());
        let matrices = b
            .world_matrices(&nodes)?
            .iter()
            .map(|m| placement * glam::Mat4::from_cols_array(m))
            .collect::<Vec<_>>();
        ensure!(matrices.iter().all(|m| m.is_finite()), "E_TRANSFORM");
        Ok(InstanceFrame {
            asset: asset.clone(),
            matrices,
        })
    }
}

#[derive(Default, Clone)]
pub struct Placements {
    registry: Registry,
    places: BTreeMap<EntityId, Placement>,
}
impl Placements {
    pub fn add(
        &mut self,
        entity: EntityId,
        candidate: PreparedAsset,
        place: Placement,
    ) -> Result<Handle> {
        ensure!(!self.places.contains_key(&entity), "E_DUPLICATE");
        place.frame(&candidate)?;
        let mut trial = self.registry.clone();
        let h = trial.insert(candidate)?;
        let mut parts = place.anchors.clone();
        parts.extend(place.overrides.keys().cloned());
        parts.sort();
        parts.dedup();
        trial.bind(h, entity.clone(), parts)?;
        self.registry = trial;
        self.places.insert(entity, place);
        Ok(h)
    }
    pub fn registry(&self) -> &Registry {
        &self.registry
    }
    pub fn get(&self, entity: &EntityId) -> Result<&Placement> {
        self.places.get(entity).context("E_ENTITY")
    }
    pub fn frame(&self, entity: &EntityId) -> Result<InstanceFrame> {
        let asset = self.registry.get(self.registry.handle(entity)?)?;
        self.get(entity)?.frame(asset)
    }
    pub fn translate(&mut self, entity: &EntityId, pos: [f32; 3]) -> Result<()> {
        ensure!(pos.iter().all(|v| v.is_finite()), "E_TRANSFORM");
        self.places.get_mut(entity).context("E_ENTITY")?.translation = pos;
        Ok(())
    }
    pub fn stage(&self, candidate: PreparedAsset) -> Result<SwapPlan> {
        let plan = self.registry.stage(candidate.clone())?;
        for (id, p) in &self.places {
            if self.registry.get(self.registry.handle(id)?)?.asset_id == candidate.asset_id {
                p.frame(&candidate)
                    .with_context(|| format!("E_RECONCILE {id}"))?;
            }
        }
        Ok(plan)
    }
    pub fn commit_at_tick(&mut self, plan: SwapPlan, tick: Tick) -> Result<AssetDiff> {
        self.registry.commit_at_tick(plan, tick)
    }
    pub fn remove(&mut self, entity: &EntityId) -> Result<()> {
        self.registry.unbind(entity)?;
        self.places.remove(entity);
        Ok(())
    }
}
