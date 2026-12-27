use crate::level::Level;
use anyhow::Result;
use glam::{Vec2, Vec3};
use ronin_world::World;
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub flags: Flags,
    #[serde(default)]
    pub items: std::collections::BTreeMap<String, u32>,
    #[serde(default)]
    pub custom_flags: std::collections::BTreeMap<String, bool>,
    #[serde(default)]
    pub script_state: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub objective: Option<String>,
    #[serde(default)]
    pub clips: std::collections::BTreeMap<String, (String, u64)>,
    #[serde(default)]
    pub event_data: std::collections::BTreeMap<String, serde_json::Value>,
    pub inventory: Inventory,
    pub position: [f32; 3],
    pub gate_ticks: u32,
    pub lid_ticks: u32,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub crossing: bool,
    pub vertical_velocity: f32,
    pub walking: bool,
    #[serde(default)]
    pub locomotion: ronin_animation::Locomotion,
    pub target: Option<String>,
    pub contacts: Vec<String>,
    pub events: Vec<String>,
}

impl Progress {
    pub fn gate_phase(&self) -> f32 {
        self.gate_ticks as f32 / 60.
    }
    pub fn lid_phase(&self) -> f32 {
        self.lid_ticks as f32 / 60.
    }
    pub(crate) fn event(&mut self, name: &str) {
        self.events.push(name.into());
    }
    pub(crate) fn find_target(&self, world: &World, level: &Level) -> Result<Option<String>> {
        let feet = Vec3::from_array(self.position);
        let mut nearest = None;
        let mut best = f32::INFINITY;
        for id in world.query("Interaction")? {
            if matches!(id.0.as_str(),"gate_frame" if self.flags.gate_open)
                || matches!(id.0.as_str(),"key" if self.flags.key_taken)
                || matches!(id.0.as_str(),"reward_chest" if self.flags.chest_open)
                || matches!(id.0.as_str(),"altar" if self.flags.victory)
            {
                continue;
            }
            let t = world.global(&id)?.w_axis.truncate();
            let d = Vec2::new(feet.x - t.x, feet.z - t.z).length();
            let range = world.component(&id, "Interaction")?["range_m"]
                .as_f64()
                .unwrap_or_default() as f32;
            if d > range || d >= best || (t.y - feet.y).abs() > 1.8 {
                continue;
            }
            let aim = t + Vec3::Y * if id.0 == "reward_chest" { 0.42 } else { 1. };
            if level.visible((feet + Vec3::Y * 1.2).to_array(), aim.to_array(), &id.0)? {
                nearest = Some(id.0);
                best = d;
            }
        }
        Ok(nearest)
    }
    pub(crate) fn interact(&mut self) {
        match self.target.as_deref() {
            Some("key") if !self.flags.key_taken => {
                self.flags.key_taken = true;
                self.inventory.key = 1;
                self.event("key_collected");
            }
            Some("gate_frame") if !self.flags.gate_open => {
                if self.inventory.key == 1 {
                    self.inventory.key = 0;
                    self.flags.gate_open = true;
                    self.event("gate_opened");
                } else {
                    self.event("gate_denied");
                }
            }
            Some("reward_chest") if self.flags.crossed && !self.flags.chest_open => {
                self.inventory.seal = 1;
                self.flags.chest_open = true;
                self.event("seal_collected");
            }
            Some("altar")
                if self.inventory.seal == 1 && self.flags.chest_open && !self.flags.victory =>
            {
                self.inventory.seal = 0;
                self.flags.victory = true;
                self.event("victory");
            }
            _ => self.event("interaction_denied"),
        }
    }
}
