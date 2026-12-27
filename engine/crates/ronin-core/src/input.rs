//! A device-neutral input sample for one simulation tick.
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct InputFrame {
    /// Signed axes. Simultaneous full-strength inputs on both axes are valid.
    pub movement: [f32; 2],
    /// Per-tick view delta, independent of the movement axes.
    pub look: [f32; 2],
    pub held: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputEdges {
    pub pressed: BTreeSet<String>,
    /// All active actions, including newly pressed ones.
    pub held: BTreeSet<String>,
    pub released: BTreeSet<String>,
}

impl InputFrame {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.movement.iter().all(|v| (-1.0..=1.0).contains(v)),
            "E_INPUT: movement axes must be finite and in [-1,1]"
        );
        ensure!(
            self.look.iter().all(|v| v.is_finite()),
            "E_INPUT: non-finite look delta"
        );
        ensure!(
            self.held
                .iter()
                .all(|s| !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control)),
            "E_INPUT: empty or malformed action name"
        );
        Ok(())
    }
    /// Derive transitions for this frame with respect to the preceding tick.
    pub fn edges(&self, previous: &Self) -> InputEdges {
        InputEdges {
            pressed: self.held.difference(&previous.held).cloned().collect(),
            held: self.held.clone(),
            released: previous.held.difference(&self.held).cloned().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn press_hold_and_release_are_ordered_and_replayable() -> Result<()> {
        let frame = |names: &[&str]| InputFrame {
            held: names.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let first = frame(&["right", "jump"]);
        let next = frame(&["right", "dash"]);
        let edges = next.edges(&first);
        assert_eq!(edges.pressed, frame(&["dash"]).held);
        assert_eq!(edges.held, next.held);
        assert_eq!(edges.released, frame(&["jump"]).held);
        let repeated = next.edges(&next);
        assert!(repeated.pressed.is_empty() && repeated.released.is_empty());
        assert_eq!(next, serde_json::from_slice(&serde_json::to_vec(&next)?)?);
        assert_eq!(edges, serde_json::from_slice(&serde_json::to_vec(&edges)?)?);
        Ok(())
    }
    #[test]
    fn axes_and_names_are_validated() {
        let mut frame = InputFrame {
            movement: [1., -1.],
            look: [12., -3.],
            ..Default::default()
        };
        assert!(frame.validate().is_ok());
        for v in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            frame.look[0] = v;
            assert!(frame.validate().is_err());
        }
        frame.look = [0.; 2];
        for v in [1.01, -1.01, f32::NAN] {
            frame.movement[0] = v;
            assert!(frame.validate().is_err());
        }
        frame.movement = [0.; 2];
        for name in ["", " ", "\njump", "a\0b"] {
            frame.held = [name.to_owned()].into();
            assert!(frame.validate().is_err());
        }
    }
}
