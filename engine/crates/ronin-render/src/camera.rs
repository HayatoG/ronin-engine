use crate::Camera;
use anyhow::{Result, bail, ensure};
use glam::{Mat4, Quat, Vec3};
use ronin_game::Game;

pub const NEAR: f32 = 0.045;
pub const FAR: f32 = 100.0;
impl Camera {
    pub fn look(eye: Vec3, target: Vec3, aspect: f32, ortho: bool) -> Result<Self> {
        Self::oriented(eye, target, Vec3::Y, aspect, ortho.then_some(7.))
    }

    fn oriented(
        eye: Vec3,
        target: Vec3,
        up: Vec3,
        aspect: f32,
        radius: Option<f32>,
    ) -> Result<Self> {
        let direction = target - eye;
        ensure!(
            aspect.is_finite()
                && aspect > 0.
                && eye.is_finite()
                && target.is_finite()
                && direction.length_squared().is_finite()
                && direction.cross(up).length_squared() > 1e-8,
            "E_CAMERA: degenerate view"
        );
        let view = Mat4::look_at_rh(eye, target, up);
        let projection = if let Some(radius) = radius {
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
        let view_proj = projection * view;
        ensure!(
            view_proj.is_finite()
                && view_proj.determinant() != 0.
                && view_proj.inverse().is_finite(),
            "E_CAMERA: invalid projection"
        );
        Ok(Self {
            eye,
            target,
            view_proj,
            orthographic: radius.is_some(),
        })
    }

    /// The free perspective camera requires both endpoints in world metres.
    /// A named preset never silently discards explicit framing arguments.
    pub fn named(
        game: &Game,
        name: &str,
        width: u32,
        height: u32,
        eye: Option<[f32; 3]>,
        target: Option<[f32; 3]>,
    ) -> Result<Self> {
        if name == "free" {
            let (Some(eye), Some(target)) = (eye, target) else {
                bail!("E_CAMERA: free requires eye and target")
            };
            return Self::look(
                eye.into(),
                target.into(),
                width as f32 / height as f32,
                false,
            );
        }
        ensure!(
            eye.is_none() && target.is_none(),
            "E_CAMERA: eye and target require free"
        );
        Self::game(game, name, width, height)
    }

    pub fn game(game: &Game, name: &str, width: u32, height: u32) -> Result<Self> {
        ensure!(width > 0 && height > 0, "E_CAMERA: empty image");
        let aspect = width as f32 / height as f32;
        let p = Vec3::from_array(game.state.position);
        let (eye, target, ortho) = match name {
            // Fixed world-space framing of the 12 × 18 m floor. Moving an
            // occluder must not change the view used for an A/B measurement.
            "top" => {
                let target = Vec3::new(0., 0., -1.);
                let radius = 9.75_f32.max(6.75 / aspect);
                return Self::oriented(
                    target + Vec3::Y * 24.,
                    target,
                    Vec3::NEG_Z,
                    aspect,
                    Some(radius),
                );
            }
            "isometric" => {
                // A body diagonal and parallel projection give equal screen
                // lengths to the three positive unit axes at 120° intervals.
                let target = Vec3::new(0., 0.8, -1.);
                let radius = 8.5_f32.max(11.5 / aspect);
                return Self::oriented(
                    target + Vec3::splat(14.),
                    target,
                    Vec3::Y,
                    aspect,
                    Some(radius),
                );
            }
            "player" | "player_camera" => {
                let (eye, target) = chase(game, p)?;
                (eye, target, false)
            }
            "overview" => (Vec3::new(5.9, 6.4, 8.25), Vec3::new(0., 0.8, -1.5), false),
            "orthographic" => (Vec3::new(7.8, 14., 9.), Vec3::new(0., 0., -1.), true),
            _ => bail!("E_CAMERA: unknown camera {name}"),
        };
        Self::look(eye, target, aspect, ortho)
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

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;
    use std::path::Path;

    fn scene() -> Result<Game> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
        Game::open(&root, "courtyard", 48291)
    }

    #[test]
    fn map_is_vertical_and_isometric_axes_are_equally_foreshortened() -> Result<()> {
        let game = scene()?;
        for (width, height) in [(1280, 720), (720, 1280), (601, 601)] {
            let top = Camera::game(&game, "top", width, height)?;
            let iso = Camera::game(&game, "isometric", width, height)?;
            for camera in [top, iso] {
                assert!(camera.orthographic);
                for x in [-6., 6.] {
                    for z in [-10., 8.] {
                        let [u, v, d] = camera.project(Vec3::new(x, 0., z), width, height).unwrap();
                        assert!(u > 0. && u < width as f32 && v > 0. && v < height as f32);
                        assert!((0.0..=1.).contains(&d));
                    }
                }
            }
            let axis = |cam: Camera, offset: Vec3| {
                let [x, y, _] = cam.project(cam.target + offset, width, height).unwrap();
                Vec2::new(x - width as f32 / 2., y - height as f32 / 2.)
            };
            assert_eq!(top.eye - top.target, Vec3::Y * 24.);
            assert!(axis(top, Vec3::Y).length() < 1e-4);
            assert!(axis(top, Vec3::NEG_Z).y < 0.);
            assert!(axis(top, Vec3::X).x > 0.);
            let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| axis(iso, v));
            for i in 0..3 {
                let (a, b) = (axes[i], axes[(i + 1) % 3]);
                assert!((a.length() - b.length()).abs() < 0.0002);
                assert!((a.normalize().dot(b.normalize()) + 0.5).abs() < 1e-5);
            }
        }
        Ok(())
    }

    #[test]
    fn named_requires_unambiguous_finite_framing() -> Result<()> {
        let game = scene()?;
        let eye = [1., 3., 5.];
        let target = [0., 1., 0.];
        let free = Camera::named(&game, "free", 800, 400, Some(eye), Some(target))?;
        assert_eq!(
            free.view_proj,
            Camera::look(eye.into(), target.into(), 2., false)?.view_proj
        );
        for name in [
            "player",
            "player_camera",
            "overview",
            "orthographic",
            "isometric",
            "top",
        ] {
            let camera = Camera::named(&game, name, 800, 400, None, None)?;
            assert_eq!(
                camera.view_proj,
                Camera::game(&game, name, 800, 400)?.view_proj
            );
            assert!(Camera::named(&game, name, 800, 400, Some(eye), Some(target)).is_err());
        }
        for (from, to) in [
            (None, Some(target)),
            (Some(eye), None),
            (Some(eye), Some(eye)),
            (Some([f32::NAN; 3]), Some(target)),
            (Some([f32::MAX; 3]), Some(target)),
        ] {
            assert!(Camera::named(&game, "free", 800, 400, from, to).is_err());
        }
        assert!(Camera::named(&game, "free", 800, 0, Some(eye), Some(target)).is_err());
        assert!(Camera::named(&game, "top", 0, 400, None, None).is_err());
        assert!(Camera::named(&game, "other", 800, 400, None, None).is_err());
        Ok(())
    }
}
