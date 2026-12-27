//! Runtime asset preparation and publication across a tick boundary.
mod live;
mod registry;
pub mod runtime;
use anyhow::{Result, ensure};
pub use live::*;
pub use registry::*;
use ronin_asset::AssetBundle;
pub use ronin_core::{AssetId, EntityId, PartId, RevisionId, Tick};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone)]
pub struct PreparedAsset {
    pub asset_id: AssetId,
    pub revision: RevisionId,
    pub bundle: Arc<AssetBundle>,
    pub cpu: Arc<runtime::CpuAssets>,
    pub bindings: BTreeMap<PartId, usize>,
}
thread_local! {
    static PREPARATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Preparation calls on this thread, independent of other workers or tests.
pub fn preparations() -> u64 {
    PREPARATIONS.get()
}

impl PreparedAsset {
    pub fn new(asset_id: AssetId, bundle: AssetBundle) -> Result<Self> {
        PREPARATIONS.set(PREPARATIONS.get().saturating_add(1));
        ensure!(
            !asset_id.0.trim().is_empty() && !bundle.revision.trim().is_empty(),
            "E_ID"
        );
        bundle.validate()?;
        let bindings = bundle
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (PartId(n.id.clone()), i))
            .collect();
        Ok(Self {
            asset_id,
            revision: RevisionId(bundle.revision.clone()),
            cpu: Arc::new(runtime::CpuAssets::prepare(&bundle)?),
            bundle: Arc::new(bundle),
            bindings,
        })
    }
}
pub trait AssetSource {
    fn prepare(&self, asset_id: AssetId) -> Result<PreparedAsset>;
}

pub trait AssetRegistry {
    fn stage(&self, asset: PreparedAsset) -> Result<SwapPlan>;
    fn commit_at_tick(&mut self, plan: SwapPlan, tick: Tick) -> Result<AssetDiff>;
}
impl AssetRegistry for Registry {
    fn stage(&self, asset: PreparedAsset) -> Result<SwapPlan> {
        Registry::stage(self, asset)
    }
    fn commit_at_tick(&mut self, plan: SwapPlan, tick: Tick) -> Result<AssetDiff> {
        Registry::commit_at_tick(self, plan, tick)
    }
}
