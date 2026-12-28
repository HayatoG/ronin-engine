//! Authoritative gameplay data. The VM reads these maps, never the v1 views.
use crate::level::Level;
use anyhow::{Context, Result};
use glam::{Vec2, Vec3};
use ronin_world::World;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Forward,
    Reverse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameEvent {
    pub name: String,
    pub source: String,
    pub target: Option<String>,
    pub data: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    #[serde(rename = "inventory")]
    pub items: BTreeMap<String, u32>,
    #[serde(rename = "flags")]
    pub custom_flags: BTreeMap<String, bool>,
    #[serde(default)]
    pub script_state: BTreeMap<String, Value>,
    pub objective: Option<String>,
    /// Each explicit playback holds its final pose until replaced.
    #[serde(default)]
    pub clips: BTreeMap<String, (String, u64)>,
    #[serde(default)]
    pub traversing: BTreeMap<String, Direction>,
    #[serde(default)]
    pub event_records: Vec<GameEvent>,
    #[serde(default)]
    pub event_data: BTreeMap<String, Value>,
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub vertical_velocity: f32,
    pub walking: bool,
    #[serde(default)]
    pub locomotion: ronin_animation::Locomotion,
    pub target: Option<String>,
    pub contacts: Vec<String>,
    pub events: Vec<String>,
    #[serde(skip)]
    pub flags: crate::Flags,
    #[serde(skip)]
    pub inventory: crate::Inventory,
    #[serde(skip)]
    pub gate_ticks: u32,
    #[serde(skip)]
    pub lid_ticks: u32,
    #[serde(skip)]
    pub crossing: bool,
}

#[derive(Serialize)]
pub(crate) struct Interaction {
    pub actor: String,
    pub entity: Option<String>,
    pub action: Option<String>,
    pub target: Option<String>,
}

impl Progress {
    pub(crate) fn clear_events(&mut self) {
        self.events.clear();
        self.event_data.clear();
        self.event_records.clear();
    }

    pub(crate) fn interaction(
        &self,
        actor: &str,
        world: &World,
        level: &Level,
    ) -> Result<Interaction> {
        let mut hit = Interaction {
            actor: actor.into(),
            entity: None,
            action: None,
            target: None,
        };
        let feet = Vec3::from_array(self.position);
        let mut best = f32::INFINITY;
        for id in world.query("Interaction")? {
            let parts = &world.entity(&id)?.components;
            let policy = parts.get("InteractionPolicy");
            if policy
                .and_then(|v| v["disabled_by"].as_str())
                .is_some_and(|key| self.custom_flags.get(key) == Some(&true))
            {
                continue;
            }
            let spec = &parts["Interaction"];
            let t = world.global(&id)?.w_axis.truncate();
            let d = Vec2::new(feet.x - t.x, feet.z - t.z).length();
            let range = spec["range_m"].as_f64().context("E_COMPONENT: range")? as f32;
            if d > range || d >= best || (t.y - feet.y).abs() > ronin_physics::HEIGHT {
                continue;
            }
            let height = policy
                .and_then(|v| v["aim_height_m"].as_f64())
                .unwrap_or(1.) as f32;
            let aim = world.local_to_world(&id, Vec3::Y * height)?;
            let target = spec["target"].as_str().unwrap_or(&id.0);
            if level.visible((feet + Vec3::Y * 1.2).to_array(), aim.to_array(), &id.0)? {
                hit.target = Some(target.to_owned());
                hit.action = spec["action"].as_str().map(str::to_owned);
                hit.entity = Some(id.0);
                best = d;
            }
        }
        Ok(hit)
    }
}
