use anyhow::Result;
use ronin_assets::{AssetSource, Registry, runtime::RuntimeSource};
use std::sync::Arc;
#[test]
fn mixed_collision_cache_cannot_publish() -> Result<()> {
    let mut registry = Registry::default();
    let mut p = RuntimeSource {
        glb: include_bytes!("../../../../examples/game/chest/model.glb"),
        manifest: include_bytes!("../../../../examples/game/chest/model.ronin.json"),
    }
    .prepare("oak".into())?;
    Arc::make_mut(&mut p.cpu).colliders.clear();
    let err = registry.insert(p).unwrap_err();
    assert!(err.to_string().contains("E_CPU_BINDINGS"));
    assert!(registry.is_empty());
    Ok(())
}
