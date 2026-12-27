//! Runtime asset preparation and publication across a tick boundary.
use anyhow::{Result, ensure};
use ronin_asset::AssetBundle;
pub use ronin_core::{AssetId, EntityId, PartId, RevisionId, Tick};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone)]
pub struct PreparedAsset {
    pub asset_id: AssetId,
    pub revision: RevisionId,
    pub bundle: Arc<AssetBundle>,
    pub bindings: BTreeMap<PartId, usize>,
}
impl PreparedAsset {
    pub fn new(asset_id: AssetId, bundle: AssetBundle) -> Result<Self> {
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
            bundle: Arc::new(bundle),
            bindings,
        })
    }
}
pub trait AssetSource {
    fn prepare(&self, asset_id: AssetId) -> Result<PreparedAsset>;
}
