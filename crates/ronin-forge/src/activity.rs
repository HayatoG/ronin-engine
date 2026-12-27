//! Current-thread work counters. Measurements are deltas, so concurrent tools
//! cannot reset a neighbour's totals or attribute unrelated work to one edit.
use serde::Serialize;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Activity {
    pub image_decodes: u64,
    pub mesh_rebuilds: u64,
    pub simplifications: u64,
    pub inspection_builds: u64,
    pub materialized_bytes: u64,
}
thread_local! {static TOTAL:Cell<Activity>=const{Cell::new(Activity{image_decodes:0,mesh_rebuilds:0,simplifications:0,inspection_builds:0,materialized_bytes:0})};}
pub(crate) fn add(f: impl FnOnce(&mut Activity)) {
    let mut x = TOTAL.get();
    f(&mut x);
    TOTAL.set(x);
}
impl Activity {
    pub fn snapshot() -> Self {
        Self {
            simplifications: ronin_bake::lod::calls_on_thread(),
            ..TOTAL.get()
        }
    }
    pub fn since(self) -> Self {
        let now = Self::snapshot();
        Self {
            image_decodes: now.image_decodes - self.image_decodes,
            mesh_rebuilds: now.mesh_rebuilds - self.mesh_rebuilds,
            simplifications: now.simplifications - self.simplifications,
            inspection_builds: now.inspection_builds - self.inspection_builds,
            materialized_bytes: now.materialized_bytes - self.materialized_bytes,
        }
    }
}
