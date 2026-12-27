//! Node-local rigid colliders, in metres. Each shape is attached to the same
//! animated world transform as its node. No geometry resource is required.
use anyhow::{Result, ensure};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collider {
    pub node: usize,
    pub shape: Shape,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Box {
        center: [f32; 3],
        half_extents: [f32; 3],
    },
    Sphere {
        center: [f32; 3],
        radius: f32,
    },
    /// Segment along local Y, capped with two hemispheres. Overall height is
    /// 2 * (half_height + radius). Zero half_height is a sphere.
    Capsule {
        center: [f32; 3],
        half_height: f32,
        radius: f32,
    },
    /// Closed convex hull of these points. Point order carries no topology.
    Convex {
        points: Arc<[[f32; 3]]>,
    },
}

impl Collider {
    pub fn validate(&self, node_count: usize) -> Result<()> {
        ensure!(self.node < node_count, "E_REFERENCE: collider node");
        let finite = |v: &[f32; 3]| v.iter().all(|x| x.is_finite());
        let positive = |x: &f32| x.is_finite() && *x > 0.;
        let valid = match &self.shape {
            Shape::Box {
                center,
                half_extents,
            } => finite(center) && half_extents.iter().all(positive),
            Shape::Sphere { center, radius } => finite(center) && positive(radius),
            Shape::Capsule {
                center,
                half_height,
                radius,
            } => {
                finite(center) && positive(radius) && half_height.is_finite() && *half_height >= 0.
            }
            Shape::Convex { points } => {
                (4..=65_536).contains(&points.len())
                    && points.iter().all(finite)
                    && has_volume(points)
            }
        };
        ensure!(valid, "E_COLLIDER: invalid dimensions or degenerate hull");
        Ok(())
    }
}

/// Reject coplanar, collinear and repeated input in linear time. Resolve the
/// longest baseline and the largest triangle before testing plane distances.
fn has_volume(points: &[[f32; 3]]) -> bool {
    let origin = DVec3::from_array(points[0].map(f64::from));
    let offsets = points
        .iter()
        .map(|p| DVec3::from_array(p.map(f64::from)) - origin);
    let longest = |a: &DVec3, b: &DVec3| a.length_squared().total_cmp(&b.length_squared());
    let axis = offsets.clone().max_by(longest).unwrap_or_default();
    let normal = offsets
        .clone()
        .map(|v| axis.cross(v))
        .max_by(longest)
        .unwrap_or_default();
    let tolerance = axis.length() * normal.length() * 1e-12;
    offsets.into_iter().any(|v| v.dot(normal).abs() > tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_references_dimensions_and_degenerate_hulls() {
        let mut collider = Collider {
            node: 0,
            shape: Shape::Sphere {
                center: [0.; 3],
                radius: 0.5,
            },
        };
        assert!(collider.validate(1).is_ok());
        assert!(collider.validate(0).is_err());
        for shape in [
            Shape::Sphere {
                center: [f32::INFINITY; 3],
                radius: 1.,
            },
            Shape::Box {
                center: [0.; 3],
                half_extents: [1., 0., 1.],
            },
            Shape::Capsule {
                center: [0.; 3],
                half_height: -0.1,
                radius: 1.,
            },
            Shape::Capsule {
                center: [0.; 3],
                half_height: 0.,
                radius: f32::NAN,
            },
            Shape::Convex {
                points: Arc::new([[0.; 3]; 4]),
            },
            Shape::Convex {
                points: Arc::new([[0.; 3], [0., 1., 1.], [1., 1., 0.], [1., 2., 1.]]),
            },
        ] {
            collider.shape = shape;
            assert!(collider.validate(1).is_err());
        }
    }
}
