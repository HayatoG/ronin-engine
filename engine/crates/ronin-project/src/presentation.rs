//! Ordered, read-only selections for the HUD. Empty lists leave the slot empty.
use anyhow::{Result, ensure};
use ronin_core::presentation::{Hints, Layer, Menu, Theme};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Presentation {
    pub theme: Theme,
    pub menu: Menu,
    pub hints: Hints,
    pub messages: BTreeMap<Message, String>,
    pub icons: BTreeMap<String, Arc<Vec<Layer>>>,
    pub emblem: Option<String>,
    /// Optional artwork for the last word of a title, indexed by that word.
    pub lettering: BTreeMap<String, String>,
    pub objective_label: Option<String>,
    pub objective_icon: Option<String>,
    pub objectives: Vec<Caption>,
    pub prompts: Vec<Caption>,
    pub inventory: Vec<Caption>,
    pub notices: Vec<Caption>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    Saved,
    Loaded,
    Recovered,
    SaveFailed,
    LoadFailed,
    Recording,
    Marked,
}

/// First match wins. All specified conditions must hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Caption {
    #[schemars(length(min = 1, max = 256))]
    pub text: String,
    pub target: Option<String>,
    pub event: Option<String>,
    #[serde(default)]
    pub flags: BTreeMap<String, bool>,
    /// Require a positive item count.
    pub item: Option<String>,
    /// Replace {count} with an item count, including zero.
    pub count: Option<String>,
    pub icon: Option<String>,
}

impl Presentation {
    pub(crate) fn validate(&self) -> Result<()> {
        let check_icon = |id: &str| {
            ensure!(self.icons.contains_key(id), "E_HUD: unknown icon {id}");
            Ok(())
        };
        for id in self
            .emblem
            .iter()
            .chain(&self.objective_icon)
            .chain(self.lettering.values())
        {
            check_icon(id)?;
        }
        for (id, layers) in &self.icons {
            super::check_id(id)?;
            ensure!(
                (1..=64).contains(&layers.len()),
                "E_HUD: invalid layer count for {id}"
            );
            for layer in layers.iter() {
                let valid = match layer {
                    Layer::Polygon { points, .. } => {
                        (3..=96).contains(&points.len())
                            && points.iter().flatten().all(|v| (-100..=100).contains(v))
                    }
                    Layer::Circle { radius, stroke, .. } => {
                        (1..=100).contains(radius) && stroke.is_none_or(|s| s > 0 && s <= *radius)
                    }
                };
                ensure!(valid, "E_HUD: invalid geometry for {id}");
            }
        }
        for slot in [
            &self.objectives,
            &self.prompts,
            &self.inventory,
            &self.notices,
        ] {
            ensure!(slot.len() <= 128, "E_HUD: too many captions");
            for row in slot {
                ensure!(
                    !row.text.trim().is_empty()
                        && row.text.chars().count() <= 256
                        && !row.text.chars().any(char::is_control),
                    "E_HUD: invalid caption"
                );
                if let Some(id) = &row.icon {
                    check_icon(id)?;
                }
            }
        }
        Ok(())
    }
}
