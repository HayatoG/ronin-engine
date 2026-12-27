//! Deterministic input-only scenarios. The game consumes one InputFrame per
//! tick, then hands back observations. No assertion can modify the simulation.

mod assertions;
mod run;
pub mod qa;
pub use run::Run;

use anyhow::{Context, Result, ensure};
pub use assertions::Assertion;
use ronin_core::{InputFrame, digest};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

pub const MAX_TICKS: u64 = 1_800;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    #[schemars(regex(pattern = "^[a-zA-Z0-9_-]+$"))]
    pub id: String,
    #[schemars(regex(pattern = "^[a-zA-Z0-9_-]+$"))]
    pub fixture: String,
    pub seed: u64,
    #[schemars(range(min = 1, max = 1800))]
    pub max_ticks: u64,
    pub inputs: Vec<Input>,
    #[schemars(length(min = 1, max = 256))]
    pub assertions: Vec<Assertion>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Input {
    #[schemars(range(min = 1, max = 1800))]
    pub tick: u64,
    pub action: Action,
    /// A new persistent axis value or a digital button level (0 or 1).
    pub value: f32,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Interact,
    MoveX,
    MoveY,
    LookX,
    LookY,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Read the named scenario under the local project's tests directory.
pub fn load(root: &Path, id: &str) -> Result<Scenario> {
    ensure!(valid_id(id), "E_ID: invalid scenario ID {id:?}");
    let path = format!("tests/{id}.json");
    let bytes = ronin_project::read_local(root, &path, 2 << 20)?;
    let scenario: Scenario =
        serde_json::from_slice(&bytes).with_context(|| format!("E_SCENARIO: {path}"))?;
    ensure!(scenario.id == id, "E_ID: {path} declares {}", scenario.id);
    scenario.validate()?;
    Ok(scenario)
}

impl Scenario {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == 1,
            "E_VERSION: scenario {}",
            self.schema_version
        );
        ensure!(
            valid_id(&self.id) && valid_id(&self.fixture),
            "E_ID: invalid scenario or fixture ID"
        );
        ensure!(
            (1..=MAX_TICKS).contains(&self.max_ticks),
            "E_LIMIT: max_ticks must be 1..={MAX_TICKS}"
        );
        ensure!(
            (1..=256).contains(&self.assertions.len()),
            "E_LIMIT: expected 1..=256 assertions"
        );
        let mut changed = BTreeSet::new();
        for input in &self.inputs {
            ensure!(
                (1..=self.max_ticks).contains(&input.tick),
                "E_INPUT: tick {} outside scenario",
                input.tick
            );
            ensure!(
                changed.insert((input.tick, input.action)),
                "E_INPUT: duplicate {:?} at tick {}",
                input.action,
                input.tick
            );
            let value = input.value;
            let valid = match input.action {
                Action::MoveX | Action::MoveY => (-1.0..=1.0).contains(&value),
                Action::LookX | Action::LookY => value.is_finite(),
                Action::Interact => value == 0. || value == 1.,
            };
            ensure!(
                valid,
                "E_INPUT: invalid {:?} value at tick {}",
                input.action,
                input.tick
            );
        }
        let mut edges = self
            .inputs
            .iter()
            .filter(|i| i.action == Action::Interact)
            .collect::<Vec<_>>();
        edges.sort_by_key(|i| i.tick);
        let mut active = false;
        for edge in edges {
            ensure!(
                active != (edge.value == 1.),
                "E_INPUT: repeated button level at tick {}",
                edge.tick
            );
            active = !active;
        }
        for assertion in &self.assertions {
            assertion.validate(self.max_ticks)?;
        }
        Ok(())
    }

    /// Frame zero represents tick one. Forward is positive move_y. The
    /// controller maps it to world -Z, so no sign conversion happens here.
    pub fn frames(&self) -> Result<Vec<InputFrame>> {
        self.validate()?;
        let mut inputs: Vec<_> = self.inputs.iter().collect();
        inputs.sort_by_key(|input| input.tick);
        let mut updates = inputs.into_iter().peekable();
        let mut held = InputFrame::default();
        let mut frames = Vec::with_capacity(self.max_ticks as usize);
        for tick in 1..=self.max_ticks {
            while let Some(input) = updates.next_if(|next| next.tick == tick) {
                match input.action {
                    Action::MoveX => held.movement[0] = input.value,
                    Action::MoveY => held.movement[1] = input.value,
                    Action::LookX => held.look[0] = input.value,
                    Action::LookY => held.look[1] = input.value,
                    Action::Interact if input.value == 1. => {
                        held.held.insert("interact".into());
                    }
                    Action::Interact => {
                        held.held.remove("interact");
                    }
                }
            }
            held.validate()?;
            frames.push(held.clone());
        }
        Ok(frames)
    }

    /// Freeze the actual input stream independently of fixture, assertions and
    /// seed. These other conditions belong in the comparison report.
    pub fn input_hash(&self) -> Result<String> {
        digest(&self.frames()?)
    }
}
