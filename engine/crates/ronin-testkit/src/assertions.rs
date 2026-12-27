use super::Scenario;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Ranges are inclusive. Omitted endpoints select the start or end of the run.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Assertion {
    EventCount {
        name: String,
        equals: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        from_tick: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        to_tick: Option<u64>,
    },
    FlagThroughout {
        name: String,
        equals: bool,
    },
    FlagAtEnd {
        name: String,
        equals: bool,
    },
    FlagAtTick {
        name: String,
        tick: u64,
        equals: bool,
    },
    InventoryAtEnd {
        name: String,
        equals: u32,
    },
    /// A script-defined item has zero units until first granted.
    ItemAtEnd {
        name: String,
        equals: u32,
    },
    /// A script-defined flag is false until set.
    CustomFlagAtEnd {
        name: String,
        equals: bool,
    },
    ContactSeen {
        /// Choose one exact part name or one entity ID.
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Match the entity ID before the first slash of entity/part.
        #[serde(skip_serializing_if = "Option::is_none")]
        entity: Option<String>,
        equals: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        from_tick: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        to_tick: Option<u64>,
    },
}

#[derive(Deserialize)]
struct Snapshot<'a> {
    tick: u64,
    #[serde(borrow)]
    flags: BTreeMap<&'a str, bool>,
    inventory: BTreeMap<&'a str, u32>,
    #[serde(default)]
    items: BTreeMap<&'a str, u32>,
    #[serde(default)]
    custom_flags: BTreeMap<&'a str, bool>,
    events: Vec<&'a str>,
    position: [f32; 3],
    contacts: Vec<&'a str>,
}

impl Assertion {
    fn bounds(&self, last: u64) -> (u64, u64) {
        match self {
            Self::EventCount {
                from_tick, to_tick, ..
            }
            | Self::ContactSeen {
                from_tick, to_tick, ..
            } => (from_tick.unwrap_or(1), to_tick.unwrap_or(last)),
            Self::FlagThroughout { .. } => (1, last),
            Self::FlagAtTick { tick, .. } => (*tick, *tick),
            Self::FlagAtEnd { .. }
            | Self::InventoryAtEnd { .. }
            | Self::ItemAtEnd { .. }
            | Self::CustomFlagAtEnd { .. } => (last, last),
        }
    }

    pub(super) fn validate(&self, last: u64) -> Result<()> {
        let (start, end) = self.bounds(last);
        ensure!(
            start >= 1 && start <= end && end <= last,
            "E_ASSERTION_RANGE: {start}..={end}, last tick {last}"
        );
        let name = match self {
            Self::EventCount { name, .. }
            | Self::FlagThroughout { name, .. }
            | Self::FlagAtEnd { name, .. }
            | Self::FlagAtTick { name, .. }
            | Self::InventoryAtEnd { name, .. } => Some(name),
            Self::ItemAtEnd { name, .. } | Self::CustomFlagAtEnd { name, .. } => {
                ensure!(
                    super::valid_id(name)
                        && name.len() <= 64
                        && !matches!(name.as_str(), "__proto__" | "constructor" | "prototype"),
                    "E_ASSERTION_NAME: invalid script identifier {name:?}"
                );
                Some(name)
            }
            Self::ContactSeen { name, entity, .. } => {
                ensure!(
                    name.is_some() != entity.is_some(),
                    "E_ASSERTION_NAME: choose exactly one contact filter"
                );
                if let Some(entity) = entity {
                    ensure!(
                        name.is_none() && !entity.trim().is_empty() && !entity.contains('/'),
                        "E_ASSERTION_NAME: choose a contact name or an entity ID"
                    );
                }
                name.as_ref()
            }
        };
        if let Some(name) = name {
            ensure!(
                !name.is_empty() && name == name.trim(),
                "E_ASSERTION_NAME: blank target"
            );
        }
        Ok(())
    }

    fn observe(&self, snapshots: &[Snapshot<'_>]) -> Result<Value> {
        // The caller validates all bounds and the entire timeline before here.
        let (start, end) = self.bounds(snapshots.len() as u64);
        let range = &snapshots[start as usize - 1..end as usize];
        let mut row = serde_json::to_value(self)?;
        let actual = match self {
            Self::FlagThroughout { name, equals } => {
                let mut actual = *equals;
                for snapshot in range {
                    let seen = *snapshot
                        .flags
                        .get(name.as_str())
                        .with_context(|| format!("E_SNAPSHOT: missing {name}"))?;
                    if seen != *equals && actual == *equals {
                        row["first_mismatch"] = json!(snapshot.tick);
                        actual = seen;
                    }
                }
                json!(actual)
            }
            Self::EventCount { name, .. } => {
                let count = range
                    .iter()
                    .flat_map(|s| &s.events)
                    .filter(|event| **event == name.as_str())
                    .count();
                json!(count)
            }
            Self::ContactSeen { name, entity, .. } => {
                let first = range.iter().find_map(|s| {
                    s.contacts
                        .iter()
                        .find(|contact| {
                            name.as_deref().is_none_or(|n| n == **contact)
                                && entity
                                    .as_deref()
                                    .is_none_or(|id| contact.split('/').next() == Some(id))
                        })
                        .map(|contact| (s, contact))
                });
                if let Some((s, contact)) = first {
                    row["first_contact"] =
                        json!({"tick":s.tick, "name":contact, "position":s.position});
                }
                json!(first.is_some())
            }
            Self::FlagAtEnd { name, .. } | Self::FlagAtTick { name, .. } => {
                let flag = range[0]
                    .flags
                    .get(name.as_str())
                    .with_context(|| format!("E_SNAPSHOT: missing flag {name} at tick {start}"))?;
                json!(flag)
            }
            Self::ItemAtEnd { name, .. } => {
                json!(range[0].items.get(name.as_str()).copied().unwrap_or(0))
            }
            Self::CustomFlagAtEnd { name, .. } => {
                json!(
                    range[0]
                        .custom_flags
                        .get(name.as_str())
                        .copied()
                        .unwrap_or(false)
                )
            }
            Self::InventoryAtEnd { name, .. } => {
                let count = range[0].inventory.get(name.as_str()).with_context(|| {
                    format!("E_SNAPSHOT: missing inventory {name} at tick {start}")
                })?;
                json!(count)
            }
        };
        row["ok"] = json!(actual == row["equals"]);
        row["actual"] = actual;
        row["from_tick"] = json!(start);
        row["to_tick"] = json!(end);
        Ok(row)
    }
}

impl Scenario {
    /// A failed expectation is a normal report. Gapped, malformed or
    /// incomplete observations are errors, even for negative assertions.
    pub fn evaluate(&self, snapshots: &[Value]) -> Result<Value> {
        self.validate()?;
        ensure!(
            snapshots.len() == self.max_ticks as usize,
            "E_SNAPSHOT: expected {} ticks, got {}",
            self.max_ticks,
            snapshots.len()
        );
        let mut timeline = Vec::with_capacity(snapshots.len());
        for (index, value) in snapshots.iter().enumerate() {
            let tick = index as u64 + 1;
            let sample = Snapshot::deserialize(value)
                .with_context(|| format!("E_SNAPSHOT: malformed observation for tick {tick}"))?;
            ensure!(
                sample.tick == tick,
                "E_SNAPSHOT: expected tick {tick}, got {}",
                sample.tick
            );
            ensure!(
                sample.position.iter().all(|x| x.is_finite()),
                "E_SNAPSHOT: invalid position at tick {tick}"
            );
            ensure!(
                sample.events.iter().all(|s| super::valid_id(s)),
                "E_SNAPSHOT: invalid event name"
            );
            timeline.push(sample);
        }
        let assertions = self
            .assertions
            .iter()
            .map(|a| a.observe(&timeline))
            .collect::<Result<Vec<_>>>()?;
        let ok = assertions.iter().all(|row| row["ok"] == true);
        Ok(json!({"ok":ok,"code":if ok {"OK"} else {"E_ASSERTION"},"assertions":assertions}))
    }
}
