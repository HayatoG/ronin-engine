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
                let (eye, target) = chase(game, p)?;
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

fn chase(game: &Game, position: Vec3) -> Result<(Vec3, Vec3)> {
    let yaw = Quat::from_rotation_y(-game.state.yaw);
    let pitch = Quat::from_rotation_x(-game.state.pitch.clamp(-0.82, 0.85));
    let pivot = position + Vec3::Y * 1.34;
    let desired = pivot + yaw * pitch * Vec3::new(1.47, 1.02, 3.56);
    let mut eye = game.level.camera_eye(pivot, desired)?;
    let mut target = position + Vec3::Y * 1.04 + yaw * Vec3::new(0.76, 0., -0.9);
    // A lintel or post may obstruct the shoulder but leave the centre free.
    // Try a centred, lower boom before falling back to a close view.
    if eye.distance(pivot) < 2.9 {
        let centered = game
            .level
            .camera_eye(pivot, pivot + yaw * pitch * Vec3::new(0., 0.61, 3.34))?;
        if centered.distance(pivot) > eye.distance(pivot) + 0.4 {
            eye = centered;
            target = position + Vec3::Y * 1.20 - yaw * Vec3::Z * 0.90;
        }
        if eye.distance(pivot) < 1.0 {
            target = pivot - yaw * Vec3::Z;
        }
    }
    Ok((eye, target))
}

/// Visual history never enters the game digest. Smooth the boom when moving
/// away from a wall, re-casting from the actual pivot on every presentation.
#[derive(Default)]
pub struct Chase {
    previous: Option<([f32; 3], u64)>,
    current: Option<([f32; 3], u64)>,
    shown: Option<(Vec3, Vec3, f64)>,
}
impl Chase {
    pub fn tick(&mut self, game: &Game) {
        self.previous = self.current;
        self.current = Some((game.state.position, game.tick()));
    }
    pub fn view(&mut self, game: &Game, alpha: f32, w: u32, h: u32) -> Result<Camera> {
        let p = Vec3::from_array(game.state.position);
        let alpha = alpha.clamp(0., 1.);
        let t = game.tick() as f64 + f64::from(alpha);
        let interpolated = match self.previous {
            Some((pos, tick)) if tick + 1 == game.tick() => Vec3::from_array(pos).lerp(p, alpha),
            _ => p,
        };
        let (mut eye, mut target) = chase(game, interpolated)?;
        if let Some((old, aim, stamp)) = self.shown
            && (0.0..10.).contains(&(t - stamp))
            && old.distance(eye) < 4.0
        {
            let blend = 1. - (-0.35 * (t - stamp) as f32).exp();
            eye = old.lerp(eye, blend);
            target = aim.lerp(target, blend);
        }
        eye = game.level.camera_eye(p + Vec3::Y * 1.34, eye)?;
        self.shown = Some((eye, target, t));
        Camera::look(eye, target, w as f32 / h as f32, false)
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
