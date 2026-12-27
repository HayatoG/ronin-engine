//! In-place cycles. An analytic two-link solve keeps each planted foot
//! level, while the free leg swings forward over the supporting foot.
use super::{ANKLE, HIP, Rig, SHIN, THIGH};
use glam::{EulerRot, Quat};
use ronin_asset::{Clip, Interpolation, Track, TrackValues};
use std::f32::consts::TAU;

fn stride(phase: f32, height: f32) -> [f32; 3] {
    let (sin, cos) = phase.sin_cos();
    let lift = (-sin).max(0.).powi(2);
    let forward = 0.263 * cos;
    let down = height - ANKLE - 0.116 * lift;
    let knee = ((forward * forward + down * down - THIGH * THIGH - SHIN * SHIN)
        / (2. * THIGH * SHIN))
        .clamp(-1., 1.)
        .acos();
    let hip = -forward.atan2(down) - (SHIN * knee.sin()).atan2(THIGH + SHIN * knee.cos());
    let ankle = -hip - knee - 0.25 * cos * lift;
    [hip, knee, ankle]
}

fn cycle(rig: &Rig, walking: bool) -> Clip {
    let (name, duration, steps) = if walking {
        ("walk", 1., 32)
    } else {
        ("idle", 3., 16)
    };
    let mut tracks = Vec::new();
    let mut add = |node, values| {
        tracks.push(Track {
            node,
            values,
            interpolation: Interpolation::Linear,
            times: (0..=steps)
                .map(|i| duration * i as f32 / steps as f32)
                .collect(),
        });
    };
    let phases = (0..=steps)
        .map(|i| TAU * (i % steps) as f32 / steps as f32)
        .collect::<Vec<_>>();
    let height = |t: f32| HIP - 0.006 - 0.052 * t.cos().powi(2);
    let amount = if walking { 1. } else { 0. };
    if walking {
        add(
            rig.hips,
            TrackValues::Translation(
                phases
                    .iter()
                    .map(|&t| [0.024 * t.sin(), height(t), 0.])
                    .collect(),
            ),
        );
    }
    add(
        rig.body,
        TrackValues::Weights(phases.iter().map(|&t| vec![0.5 - 0.5 * t.cos()]).collect()),
    );
    let mut rotate = |node, angles: &dyn Fn(f32) -> [f32; 3]| {
        let rotations = phases
            .iter()
            .map(|&t| {
                let [pitch, yaw, roll] = angles(t);
                Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll).to_array()
            })
            .collect();
        add(node, TrackValues::Rotation(rotations));
    };
    rotate(rig.chest, &|t| {
        [
            0.064 * amount + 0.016 * t.sin(),
            (0.027 + 0.103 * amount) * t.cos(),
            -0.026 * t.sin(),
        ]
    });
    rotate(rig.head, &|t| {
        [
            -0.029 * amount + 0.024 * t.cos(),
            -0.072 * t.cos(),
            0.016 * t.sin(),
        ]
    });
    rotate(rig.scarf, &|t| {
        [
            0.075 * t.sin() + 0.24 * amount,
            0.09 * t.cos(),
            -0.078 * t.sin(),
        ]
    });
    for (i, leg) in rig.limbs.iter().enumerate() {
        let side = if i == 0 { 1. } else { -1. };
        if walking {
            for (slot, node) in [leg.thigh, leg.shin, leg.foot].into_iter().enumerate() {
                rotate(node, &|t| {
                    [stride(t + i as f32 * TAU * 0.5, height(t))[slot], 0., 0.]
                });
            }
        }
        rotate(leg.arm, &|t| {
            [
                0.026 + (0.019 + 0.41 * amount) * side * t.cos(),
                0.,
                side * (0.042 + 0.015 * t.sin()),
            ]
        });
        rotate(leg.forearm, &|t| {
            [-0.19 + 0.11 * amount * side * t.cos(), 0., -0.085 * side]
        });
    }
    Clip {
        id: name.into(),
        tracks,
    }
}

pub(super) fn clips(rig: &Rig) -> Vec<Clip> {
    vec![cycle(rig, false), cycle(rig, true)]
}
