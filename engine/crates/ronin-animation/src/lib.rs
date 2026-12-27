//! Local-space animation. Simulation owns translation in the scene. Locomotion
//! clips are in place and their horizontal root keys cannot move the capsule.
use anyhow::{Context, Result, ensure};
use glam::{Quat, Vec3};
use ronin_asset::{AssetBundle, Node};
use serde::{Deserialize, Serialize};
const FADE: u8 = 10;
const STRIDE: u8 = 40;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locomotion {
    fade: u8,
    cursor: u8,
}

#[derive(Clone)]
pub struct Pose {
    pub nodes: Vec<Node>,
    pub matrices: Vec<[f32; 16]>,
}

impl Pose {
    pub fn sample(bundle: &AssetBundle, clip: usize, phase: f32) -> Result<Self> {
        ensure!((0.0..=1.0).contains(&phase), "E_PHASE: must be normalized");
        let time = bundle
            .clips
            .get(clip)
            .context("E_CLIP: invalid index")?
            .duration()
            * phase;
        Self::new(bundle, bundle.sample(clip, time)?)
    }
    fn new(bundle: &AssetBundle, nodes: Vec<Node>) -> Result<Self> {
        let matrices = bundle.world_matrices(&nodes)?;
        Ok(Self { nodes, matrices })
    }
}

impl Locomotion {
    /// Two planted feet per stride. A paused frame or another view cannot
    /// create duplicate markers because only a game tick calls advance.
    pub fn advance(&mut self, walking: bool) -> Option<&'static str> {
        if !walking {
            self.fade = self.fade.saturating_sub(1);
            if self.fade == 0 {
                self.cursor = 0;
            }
            return None;
        }
        self.fade = self.fade.saturating_add(1).min(FADE);
        self.cursor = (self.cursor + 1) % STRIDE;
        match self.cursor {
            10 => Some("foot_left"),
            30 => Some("foot_right"),
            _ => None,
        }
    }
    pub fn weight(&self) -> f32 {
        let t = f32::from(self.fade) / f32::from(FADE);
        t * t * (3. - 2. * t)
    }
    pub fn pose(&self, bundle: &AssetBundle, tick: u64) -> Result<Pose> {
        ensure!(
            self.fade <= FADE && self.cursor < STRIDE,
            "E_ANIMATOR: invalid cursor"
        );
        let clip = |name: &str| {
            bundle
                .clips
                .iter()
                .position(|c| c.id == name)
                .with_context(|| format!("E_CLIP: {name}"))
        };
        let idle = clip("idle")?;
        let walk = clip("walk")?;
        let duration = bundle.clips[idle].duration();
        ensure!(
            duration > 0. && bundle.clips[walk].duration() > 0.,
            "E_ANIMATOR: empty clip"
        );
        let t = ((tick as f64 / 60.) % f64::from(duration)) as f32;
        let mut nodes = bundle.sample(idle, t)?;
        let weight = self.weight();
        if weight > 0. {
            let step = bundle.sample(
                walk,
                bundle.clips[walk].duration() * f32::from(self.cursor) / f32::from(STRIDE),
            )?;
            for (a, b) in nodes.iter_mut().zip(step) {
                a.translation = Vec3::from_array(a.translation)
                    .lerp(b.translation.into(), weight)
                    .to_array();
                a.scale = Vec3::from_array(a.scale)
                    .lerp(b.scale.into(), weight)
                    .to_array();
                a.rotation = Quat::from_array(a.rotation)
                    .slerp(Quat::from_array(b.rotation), weight)
                    .normalize()
                    .to_array();
                let n = a.weights.len().max(b.weights.len());
                a.weights.resize(n, 0.);
                for (i, w) in a.weights.iter_mut().enumerate() {
                    *w += (b.weights.get(i).copied().unwrap_or_default() - *w) * weight;
                }
            }
        }
        for (n, rest) in nodes.iter_mut().zip(&bundle.nodes) {
            if n.parent.is_none() {
                for i in [0, 2] {
                    n.translation[i] = rest.translation[i];
                }
            }
        }
        Pose::new(bundle, nodes)
    }
}

#[test]
fn transition_is_reversible_and_markers_do_not_repeat() {
    let mut a = Locomotion::default();
    for _ in 0..5 {
        assert!(a.advance(true).is_none());
    }
    assert_eq!(a.weight(), 0.5);
    a.advance(false);
    assert!(a.weight() < 0.5);
    a.advance(true);
    assert_eq!(a.weight(), 0.5);
    let feet = (0..80).filter_map(|_| a.advance(true)).collect::<Vec<_>>();
    assert_eq!(feet, ["foot_left", "foot_right", "foot_left", "foot_right"]);
    assert_eq!(a.weight(), 1.);
    for _ in 0..20 {
        assert_eq!(a.advance(false), None);
    }
    assert_eq!(a, Locomotion::default());
}
