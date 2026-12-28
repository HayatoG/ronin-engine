//! The swept controller origin must enter and leave through opposite Z faces.
//! Test in local space so that scale, reflected parents and rotation all apply.
use crate::Direction;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_assets::PreparedAsset;
use serde_json::Value;

pub(super) struct Passage {
    center: Vec3,
    half: Vec3,
    inverse: Mat4,
    direction: Option<Direction>,
    pub width: f32,
}

impl Passage {
    pub fn new(spec: &Value, instance: Mat4, asset: Option<&PreparedAsset>) -> Result<Self> {
        let vector =
            |name: &str| serde_json::from_value::<[f32; 3]>(spec[name].clone()).map(Vec3::from);
        let mut center = vector("center_m")?;
        let mut half = vector("half_extents_m")?;
        // Optionally derive the local X interval from the inner faces of two
        // fixed collision parts. Rebuilt on every asset replacement.
        if let (Some(left), Some(right)) = (spec["left_part"].as_str(), spec["right_part"].as_str())
        {
            let asset = asset.context("E_PASSAGE: sides require an asset")?;
            let side = |name: &str| -> Result<_> {
                let part = asset
                    .cpu
                    .colliders
                    .iter()
                    .find(|c| asset.bundle.nodes[c.node].id == name)
                    .with_context(|| format!("E_PASSAGE: missing side {name}"))?;
                ensure!(
                    !super::level::animated(&asset.bundle, part.node),
                    "E_PASSAGE: moving side {name}"
                );
                Ok(&part.rest_bounds)
            };
            let lo = side(left)?.max[0];
            let hi = side(right)?.min[0];
            center.x = (lo + hi) * 0.5;
            half.x = (hi - lo) * 0.5;
        }
        let width = 2. * half.x * instance.transform_vector3(Vec3::X).length();
        let inverse = instance.inverse();
        ensure!(
            inverse.is_finite() && width.is_finite() && width > 0.,
            "E_PASSAGE: invalid volume"
        );
        let direction = match spec["direction"].as_str() {
            Some("both") => None,
            _ => Some(serde_json::from_value(spec["direction"].clone())?),
        };
        Ok(Self {
            center,
            half,
            inverse,
            direction,
            width,
        })
    }

    pub fn contains(&self, point: Vec3) -> bool {
        let local = self.inverse.transform_point3(point) - self.center;
        local.abs().cmple(self.half).all()
    }

    pub fn update(
        &self,
        previous: Vec3,
        current: Vec3,
        pending: &mut Option<Direction>,
    ) -> Option<Direction> {
        let local = |point| self.inverse.transform_point3(point) - self.center;
        let a = local(previous);
        let b = local(current);
        let inside = |p: Vec3| p.x.abs() < self.half.x && p.y.abs() < self.half.y;
        let depth = self.half.z;
        let at = |z: f32| a.lerp(b, (z - a.z) / (b.z - a.z));
        if !inside(a) || a.z.abs() > depth {
            *pending = None;
        }
        // Intersect the segment, not just its endpoints. A short volume may
        // be traversed in one tick. A side exit or retreat cancels the entry.
        for (direction, sign) in [(Direction::Forward, 1.), (Direction::Reverse, -1.)] {
            if self.direction.is_some_and(|d| d != direction) {
                continue;
            }
            if a.z * sign >= depth && b.z * sign < depth && inside(at(depth * sign)) {
                *pending = Some(direction);
            }
            if *pending == Some(direction) && a.z * sign >= -depth && b.z * sign < -depth {
                *pending = None;
                return inside(at(-depth * sign)).then_some(direction);
            }
        }
        if !inside(b) || b.z.abs() > depth {
            *pending = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use serde_json::json;

    #[test]
    fn two_faces_required_even_with_scale_rotation_reflection_and_large_steps() -> Result<()> {
        let instance = Mat4::from_scale_rotation_translation(
            Vec3::new(2., 1.5, -0.5),
            Quat::from_rotation_y(0.72),
            Vec3::new(4., -1., 8.),
        );
        let mut spec = json!({"center_m":[1,2,3],"half_extents_m":[0.5,1,0.25],"direction":"both"});
        let p = Passage::new(&spec, instance, None)?;
        assert!((p.width - 2.).abs() < 1e-5);
        let point = |x, y, z| instance.transform_point3(Vec3::new(x, y, z) + Vec3::new(1., 2., 3.));
        let (a, mid, b) = (point(0., 0., 1.), point(0., 0., 0.), point(0., 0., -1.));
        let mut pending = None;
        assert_eq!(p.update(a, b, &mut pending), Some(Direction::Forward));
        assert_eq!(p.update(b, a, &mut pending), Some(Direction::Reverse));
        assert_eq!(p.update(mid, b, &mut pending), None);
        for outside in [point(0.55, 0., 0.), point(0., 1.1, 0.), a] {
            assert_eq!(p.update(a, mid, &mut pending), None);
            assert_eq!(pending, Some(Direction::Forward));
            assert_eq!(p.update(mid, outside, &mut pending), None);
            assert_eq!(pending, None);
        }
        for (x, y) in [(0.51, 0.), (0., -1.01)] {
            assert_eq!(
                p.update(point(x, y, 1.), point(x, y, -1.), &mut pending),
                None
            );
        }
        spec["direction"] = json!("forward");
        let one_way = Passage::new(&spec, instance, None)?;
        assert_eq!(one_way.update(b, a, &mut pending), None);
        assert_eq!(one_way.update(a, mid, &mut pending), None);
        assert_eq!(one_way.update(mid, mid, &mut pending), None);
        assert_eq!(
            one_way.update(mid, b, &mut pending),
            Some(Direction::Forward)
        );
        assert_eq!(one_way.update(b, b, &mut pending), None);
        Ok(())
    }
}
