//! Read-only projections for pre-E19 consumers. Nothing here authorizes an
//! interaction, changes a clip or contributes defaults to the script maps.
use super::Progress;
use anyhow::Result;
use ronin_world::World;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flags {
    pub key_taken: bool,
    pub gate_open: bool,
    pub crossed: bool,
    pub chest_open: bool,
    pub victory: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub key: u32,
    pub seal: u32,
}

impl Progress {
    pub fn gate_phase(&self) -> f32 {
        self.gate_ticks as f32 / 60.
    }
    pub fn lid_phase(&self) -> f32 {
        self.lid_ticks as f32 / 60.
    }

    pub(crate) fn project(&mut self, world: &World, tick: u64) -> Result<()> {
        let flag = |key: &str| self.custom_flags.get(key) == Some(&true);
        self.flags = Flags {
            key_taken: flag("key_taken"),
            gate_open: flag("gate_open"),
            crossed: flag("crossed"),
            chest_open: flag("chest_open"),
            victory: flag("victory"),
        };
        self.inventory = Inventory {
            key: self.items.get("key").copied().unwrap_or_default(),
            seal: self.items.get("seal").copied().unwrap_or_default(),
        };
        self.gate_ticks = 0;
        self.lid_ticks = 0;
        self.crossing = self.flags.crossed;
        for id in world.query("InteractionPolicy")? {
            let ticks = self
                .clips
                .get(&id.0)
                .map_or(0, |(_, start)| tick.saturating_sub(*start).min(60) as u32);
            match world.component(&id, "InteractionPolicy")?["disabled_by"].as_str() {
                Some("gate_open") => {
                    self.gate_ticks = ticks;
                    self.crossing |= self.traversing.contains_key(&id.0);
                }
                Some("chest_open") => self.lid_ticks = ticks,
                _ => {}
            }
        }
        Ok(())
    }

    pub(crate) fn snapshot(&self, playable: bool) -> Value {
        let mut out = json!(self);
        // Keep script-defined entries visible to v1 custom assertions.
        out["custom_flags"] = json!(self.custom_flags);
        out["items"] = json!(self.items);
        // Victory is the common player end condition, also used by other games.
        if playable && !self.custom_flags.contains_key("victory") {
            out["flags"]["victory"] = json!(false);
        }
        if self.custom_flags.contains_key("gate_open")
            && self.custom_flags.contains_key("chest_open")
        {
            out["gate_ticks"] = json!(self.gate_ticks);
            out["lid_ticks"] = json!(self.lid_ticks);
            out["crossing"] = json!(self.crossing);
            for key in ["key_taken", "gate_open", "crossed", "chest_open", "victory"] {
                out["custom_flags"].as_object_mut().unwrap().remove(key);
            }
            for key in ["key", "seal"] {
                out["items"].as_object_mut().unwrap().remove(key);
            }
        }
        out
    }
}

/// v0/v1 slots always contained the fixed fields, even in unrelated games.
/// Only a declared content migration opts into retaining the entire view.
pub(crate) fn upgrade(data: &mut Value, keep_defaults: bool) -> Result<()> {
    use anyhow::{Context, ensure};
    let fields = data.as_object_mut().context("E_MIGRATION: progress")?;
    for field in ["gate_ticks", "lid_ticks"] {
        ensure!(
            fields
                .remove(field)
                .is_some_and(|v| v.as_u64().is_some_and(|n| n <= 60)),
            "E_MIGRATION: invalid clip phase"
        );
    }
    ensure!(
        fields.remove("crossing").is_some_and(|v| v.is_boolean()),
        "E_MIGRATION: crossing"
    );
    for (key, extra) in [("flags", "custom_flags"), ("inventory", "items")] {
        let custom = fields.remove(extra).unwrap_or(json!({}));
        let values = fields
            .get_mut(key)
            .and_then(Value::as_object_mut)
            .context("E_MIGRATION: missing map")?;
        if !keep_defaults {
            values.retain(|_, value| *value != false && *value != 0);
        }
        for (id, value) in custom.as_object().context("E_MIGRATION: expected map")? {
            ensure!(
                values.insert(id.clone(), value.clone()).is_none(),
                "E_MIGRATION: duplicate key"
            );
        }
    }
    Ok(())
}
