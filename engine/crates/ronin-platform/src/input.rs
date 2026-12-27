//! Physical keys, mouse buttons and per-tick mouse deltas for the initial
//! action map. Focus loss drops all pending input.
use ronin_core::InputFrame;
use std::collections::BTreeSet;
use winit::{dpi::PhysicalPosition, keyboard::KeyCode};

#[derive(Default)]
pub(crate) struct Controls {
    keys: BTreeSet<KeyCode>,
    menu_taps: BTreeSet<KeyCode>,
    pub click: Option<[f32; 2]>,
    left: bool,
    pressed: bool,
    cursor: Option<PhysicalPosition<f64>>,
    look: [f32; 2],
}

impl Controls {
    pub fn key(&mut self, key: KeyCode, down: bool) {
        if down {
            if self.keys.insert(key) {
                self.pressed |= key == KeyCode::KeyE;
                self.menu_taps.insert(key);
            }
        } else {
            self.keys.remove(&key);
        }
    }

    pub fn left_button(&mut self, down: bool) {
        if down && !self.left {
            self.click = self.cursor.map(|p| [p.x as f32, p.y as f32]);
        }
        self.pressed |= down && !self.left;
        self.left = down;
    }

    pub fn cursor(&mut self, position: Option<PhysicalPosition<f64>>) {
        if let (Some(prev), Some(next)) = (self.cursor, position) {
            let x = self.look[0] + (next.x - prev.x) as f32;
            let y = self.look[1] + (next.y - prev.y) as f32;
            if x.is_finite() && y.is_finite() {
                self.look = [x, y];
            }
        }
        self.cursor = position;
    }

    /// Physical debugger edges are sampled separately from simulation input.
    /// Consume them before sample() clears the pending menu presses.
    pub fn debug_taps(&mut self) -> (bool, bool) {
        (
            self.menu_taps.remove(&KeyCode::F8),
            self.menu_taps.remove(&KeyCode::Period),
        )
    }

    pub fn sample(&mut self) -> InputFrame {
        use KeyCode::*;
        let axis = |a, b| u8::from(self.keys.contains(&a) || self.keys.contains(&b)) as f32;
        let mut input = InputFrame {
            movement: [
                axis(KeyD, ArrowRight) - axis(KeyA, ArrowLeft),
                axis(KeyW, ArrowUp) - axis(KeyS, ArrowDown),
            ],
            look: std::mem::take(&mut self.look),
            ..Default::default()
        };
        // A short click between two fixed ticks still produces one press.
        if std::mem::take(&mut self.pressed) || self.left || self.keys.contains(&KeyE) {
            input.held.insert("interact".into());
        }
        for (key, action) in [
            (Escape, "pause"),
            (Enter, "confirm"),
            (Space, "confirm"),
            (ArrowUp, "previous"),
            (ArrowDown, "next"),
            (Tab, "next"),
            (KeyR, "restart"),
            (F5, "save"),
            (F9, "load"),
        ] {
            if self.menu_taps.contains(&key) || self.keys.contains(&key) {
                input.held.insert(action.into());
            }
        }
        self.menu_taps.clear();
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;

    #[test]
    fn debug_taps_are_single_edges_outside_the_action_map() {
        let mut controls = Controls::default();
        controls.key(F8, true);
        controls.key(F8, false);
        controls.key(Period, true);
        assert_eq!(controls.debug_taps(), (true, true));
        assert_eq!(controls.sample(), InputFrame::default());
        controls.key(Period, true);
        assert_eq!(controls.debug_taps(), (false, false));
        controls.key(Period, false);
        controls.key(Period, true);
        assert_eq!(controls.debug_taps(), (false, true));
        assert_eq!(controls.sample(), InputFrame::default());
    }

    #[test]
    fn opposing_keys_cancel_without_releasing_an_alias() {
        let mut c = Controls::default();
        c.key(KeyW, true);
        c.key(ArrowUp, true);
        c.key(KeyW, false);
        c.key(KeyD, true);
        assert_eq!(c.sample().movement, [1., 1.]);
        c.key(KeyA, true);
        c.key(KeyS, true);
        assert_eq!(c.sample().movement, [0., 0.]);
        c.key(KeyD, false);
        c.key(ArrowUp, false);
        assert_eq!(c.sample().movement, [-1., -1.]);
    }

    #[test]
    fn clicks_between_ticks_and_held_interactions() {
        let mut c = Controls::default();
        c.left_button(true);
        c.left_button(false);
        let click = c.sample();
        assert!(click.held.contains("interact"));
        assert!(c.sample().edges(&click).released.contains("interact"));
        c.key(KeyE, true);
        let press = c.sample();
        c.key(KeyE, true);
        assert!(c.sample().edges(&press).pressed.is_empty());
        c.left_button(true);
        c.key(KeyE, false);
        assert_eq!(c.sample(), press);
        c.left_button(false);
        assert!(c.sample().held.is_empty());
    }

    #[test]
    fn menu_tap_and_click_survive_between_ticks() {
        let mut c = Controls::default();
        c.key(KeyCode::Escape, true);
        c.key(KeyCode::Escape, false);
        c.cursor(Some(PhysicalPosition::new(12., 34.)));
        c.left_button(true);
        c.left_button(false);
        assert_eq!(c.click.take(), Some([12., 34.]));
        assert!(c.sample().held.contains("pause"));
        assert!(c.sample().held.is_empty());
    }
    #[test]
    fn look_accumulates_once_and_reentry_has_no_cursor_jump() {
        let mut c = Controls::default();
        c.cursor(Some(PhysicalPosition::new(3., 4.)));
        c.cursor(Some(PhysicalPosition::new(5., 8.)));
        c.cursor(Some(PhysicalPosition::new(6., 2.)));
        assert_eq!(c.sample().look, [3., -2.]);
        assert_eq!(c.sample().look, [0., 0.]);
        c.cursor(None);
        c.cursor(Some(PhysicalPosition::new(500., 400.)));
        assert_eq!(c.sample(), InputFrame::default());
    }
}
