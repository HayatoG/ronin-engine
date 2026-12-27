//! Gamepad adapter for the desktop action map. Call once per fixed tick on
//! the fresh keyboard/mouse frame. The first connected controller stays
//! active until unplugged. A missing controller never disables other inputs.
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
use glam::Vec2;
use ronin_core::InputFrame;

const MAP: [(Button, &str); 9] = [
    (Button::South, "interact"),
    (Button::South, "confirm"),
    (Button::Start, "pause"),
    (Button::DPadUp, "previous"),
    (Button::DPadLeft, "previous"),
    (Button::LeftTrigger, "previous"),
    (Button::DPadDown, "next"),
    (Button::DPadRight, "next"),
    (Button::RightTrigger, "next"),
];

pub struct Gamepad {
    driver: Option<Gilrs>,
    active: Option<GamepadId>,
}

impl Default for Gamepad {
    fn default() -> Self {
        Self::new()
    }
}

impl Gamepad {
    pub fn new() -> Self {
        Self {
            driver: Gilrs::new().ok(),
            active: None,
        }
    }
    pub fn connected(&self) -> bool {
        self.driver
            .as_ref()
            .is_some_and(|d| d.gamepads().next().is_some())
    }
    pub fn sample(&mut self, input: &mut InputFrame) {
        let Some(driver) = &mut self.driver else {
            return;
        };
        if self.active.is_none() {
            self.active = driver.gamepads().next().map(|(id, _)| id);
        }
        let mut taps = [false; MAP.len()];
        // Bound hotplug/axis traffic and retain a short press and release
        // even when both occur before the next game tick.
        for _ in 0..512 {
            let Some(event) = driver.next_event() else {
                break;
            };
            if self.active.is_none() {
                self.active = Some(event.id);
            }
            if self.active != Some(event.id) {
                continue;
            }
            match event.event {
                EventType::ButtonPressed(button, _) => {
                    for (i, (bound, _)) in MAP.iter().enumerate() {
                        taps[i] |= button == *bound;
                    }
                }
                EventType::Disconnected => {
                    self.active = None;
                    taps.fill(false);
                }
                _ => {}
            }
        }
        driver.inc();
        let Some(pad) = self.active.and_then(|id| driver.connected_gamepad(id)) else {
            self.active = None;
            return;
        };
        apply(
            input,
            [pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)],
            [pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)],
            taps,
            |button| pad.is_pressed(button),
        );
    }
}

fn stick(raw: [f32; 2]) -> Vec2 {
    const DEAD_ZONE: f32 = 0.14;
    let v = Vec2::from_array(raw);
    let length = v.length();
    if !length.is_finite() || length <= DEAD_ZONE {
        return Vec2::ZERO;
    }
    v / length * ((length.min(1.) - DEAD_ZONE) / (1. - DEAD_ZONE))
}

fn apply(
    input: &mut InputFrame,
    left: [f32; 2],
    right: [f32; 2],
    taps: [bool; MAP.len()],
    held: impl Fn(Button) -> bool,
) {
    let movement = Vec2::from_array(input.movement) + stick(left);
    input.movement = movement.clamp(Vec2::NEG_ONE, Vec2::ONE).to_array();
    // Positive stick Y is up. Pixel-space mouse Y is down. At the reference
    // sensitivity, 14 pixels/tick is 2.52 radians/s at full deflection.
    let look = stick(right) * Vec2::new(14., -14.);
    input.look[0] += look.x;
    input.look[1] += look.y;
    for ((button, action), tap) in MAP.into_iter().zip(taps) {
        if tap || held(button) {
            input.held.insert(action.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_device_preserves_other_inputs() {
        let mut pad = Gamepad {
            driver: None,
            active: None,
        };
        let mut input = InputFrame {
            movement: [-1., 1.],
            look: [15., 3.],
            held: ["interact".to_owned()].into(),
        };
        let before = input.clone();
        pad.sample(&mut input);
        assert!(!pad.connected());
        assert_eq!(input, before);
    }

    #[test]
    fn axes_are_radial_and_preserve_mouse_and_keyboard() {
        assert_eq!(stick([0.09, 0.09]), Vec2::ZERO);
        assert_eq!(stick([f32::NAN, 0.]), Vec2::ZERO);
        assert!((stick([1., 1.]).length() - 1.).abs() < 1e-6);
        let mut input = InputFrame {
            movement: [1., 0.],
            look: [1., 2.],
            ..Default::default()
        };
        apply(&mut input, [0., 1.], [0., 1.], [false; MAP.len()], |_| {
            false
        });
        assert_eq!(input.movement, [1., 1.]);
        assert_eq!(input.look, [1., -12.]);
        assert!(input.validate().is_ok());
    }

    #[test]
    fn taps_holds_and_menu_bindings_share_input_edges() {
        let mut first = InputFrame::default();
        let taps = MAP.map(|(b, _)| b == Button::South);
        apply(&mut first, [0.; 2], [0.; 2], taps, |b| b == Button::Start);
        assert!(first.held.contains("interact") && first.held.contains("confirm"));
        let mut second = InputFrame::default();
        apply(&mut second, [0.; 2], [0.; 2], [false; MAP.len()], |b| {
            matches!(b, Button::Start | Button::DPadDown | Button::LeftTrigger)
        });
        let edges = second.edges(&first);
        assert!(edges.released.contains("interact"));
        assert!(!edges.pressed.contains("pause"));
        assert!(edges.pressed.contains("previous") && edges.pressed.contains("next"));
    }
}
