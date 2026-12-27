use crate::Camera;
use anyhow::{Result, bail, ensure};
use glam::{Mat4, Quat, Vec3};
use ronin_game::Game;

pub const NEAR: f32 = 0.045;
pub const FAR: f32 = 100.0;
impl Camera {
    pub fn look(eye: Vec3, target: Vec3, aspect: f32, ortho: bool) -> Result<Self> {
        ensure!(
            aspect.is_finite()
                && aspect > 0.
                && eye.is_finite()
                && target.is_finite()
                && (target - eye).cross(Vec3::Y).length_squared() > 1e-8,
            "E_CAMERA: degenerate view"
        );
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let projection = if ortho {
            let radius = 7.;
            Mat4::orthographic_rh(
                -aspect * radius,
                aspect * radius,
                -radius,
                radius,
                NEAR,
                FAR,
            )
        } else {
            Mat4::perspective_rh(52f32.to_radians(), aspect, NEAR, FAR)
        };
        Ok(Self {
            eye,
            target,
            view_proj: projection * view,
            orthographic: ortho,
        })
    }
    pub fn game(game: &Game, name: &str, width: u32, height: u32) -> Result<Self> {
        let p = Vec3::from_array(game.state.position);
        let (eye, target, ortho) = match name {
            "player" | "player_camera" => {
                let orbit = Quat::from_rotation_y(-game.state.yaw);
                let target = p + Vec3::Y * 1.05 + orbit * Vec3::NEG_Z * 0.65;
                let eye = p
                    + Vec3::Y * 1.18
                    + orbit
                        * Quat::from_rotation_x(-game.state.pitch)
                        * Vec3::new(0.57, 1.32, 3.54);
                (eye, target, false)
            }
            "overview" => (Vec3::new(5.9, 6.4, 8.25), Vec3::new(0., 0.8, -1.5), false),
            "orthographic" => (Vec3::new(7.8, 14., 9.), Vec3::new(0., 0., -1.), true),
            _ => bail!("E_CAMERA: unknown camera {name}"),
        };
        Self::look(eye, target, width as f32 / height as f32, ortho)
    }
    /// Top-left pixel coordinates and device depth, both in capture convention.
    pub fn project(self, point: Vec3, width: u32, height: u32) -> Option<[f32; 3]> {
        let clip = self.view_proj * point.extend(1.);
        if clip.w <= 0. || !clip.is_finite() {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some([
            (ndc.x + 1.) * 0.5 * width as f32,
            (1. - ndc.y) * 0.5 * height as f32,
            ndc.z,
        ])
    }
}

#[test]
fn projection_has_expected_handedness_and_depth() -> Result<()> {
    for ortho in [false, true] {
        let c = Camera::look(Vec3::Z * 4., Vec3::ZERO, 2., ortho)?;
        let center = c.project(Vec3::ZERO, 640, 320).unwrap();
        assert_eq!(&center[..2], &[320., 160.]);
        assert!(c.project(Vec3::X, 640, 320).unwrap()[0] > 320.);
        assert!(c.project(Vec3::Y, 640, 320).unwrap()[1] < 160.);
        assert!(c.project(Vec3::Z, 640, 320).unwrap()[2] < center[2]);
    }
    assert!(Camera::look(Vec3::ZERO, Vec3::Y, 1., true).is_err());
    Ok(())
}
