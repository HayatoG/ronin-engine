//! Runtime animation data. Tracks use seconds, xyzw rotations, and column
//! matrices. Cubic rows are incoming derivative, value, outgoing derivative.
use crate::{AssetBundle, Node, Primitive, unique};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skin {
    pub id: String,
    pub joints: Vec<usize>,
    /// Omitted inverse binds represent identity for every joint.
    pub inverse_bind_matrices: Vec<[f32; 16]>,
    pub skeleton: Option<usize>,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Influences {
    /// Four indices into the bound skin per vertex, in skin-local order.
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Morph {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 3]>,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub tracks: Vec<Track>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Interpolation {
    Step,
    #[default]
    Linear,
    CubicSpline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub node: usize,
    pub times: Vec<f32>,
    pub interpolation: Interpolation,
    pub values: TrackValues,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackValues {
    Translation(Vec<[f32; 3]>),
    Rotation(Vec<[f32; 4]>),
    Scale(Vec<[f32; 3]>),
    /// Each row has one component per morph target.
    Weights(Vec<Vec<f32>>),
}

impl TrackValues {
    pub fn path(&self) -> &'static str {
        match self {
            Self::Translation(_) => "translation",
            Self::Rotation(_) => "rotation",
            Self::Scale(_) => "scale",
            Self::Weights(_) => "weights",
        }
    }
}

impl Clip {
    pub fn rotation(id: &str, node: usize, times: Vec<f32>, values: Vec<[f32; 4]>) -> Self {
        Self {
            id: id.to_owned(),
            tracks: vec![Track {
                node,
                times,
                interpolation: Interpolation::Linear,
                values: TrackValues::Rotation(values),
            }],
        }
    }

    pub fn duration(&self) -> f32 {
        self.tracks
            .iter()
            .filter_map(|track| track.times.last().copied())
            .fold(0., f32::max)
    }

    fn validate(&self, bundle: &AssetBundle) -> Result<()> {
        ensure!(
            !self.id.is_empty() && !self.tracks.is_empty(),
            "E_ANIMATION: missing id or tracks"
        );
        let mut targets = BTreeSet::new();
        for t in &self.tracks {
            let node = bundle
                .nodes
                .get(t.node)
                .context("E_REFERENCE: animation target")?;
            ensure!(
                targets.insert((t.node, t.values.path())),
                "E_ANIMATION: duplicate target"
            );
            let cubic = t.interpolation == Interpolation::CubicSpline;
            ensure!(
                t.times.len() >= if cubic { 2 } else { 1 }
                    && t.times.len() <= 1_000_000
                    && t.times.iter().all(|v| v.is_finite() && *v >= 0.)
                    && t.times.windows(2).all(|p| p[0] < p[1]),
                "E_ANIMATION: expected strictly increasing finite key times"
            );
            let count = t.times.len() * if cubic { 3 } else { 1 };
            let valid = match &t.values {
                TrackValues::Translation(v) | TrackValues::Scale(v) => {
                    v.len() == count && finite(v)
                }
                TrackValues::Rotation(v) => {
                    v.len() == count
                        && finite(v)
                        && v.iter()
                            .enumerate()
                            .all(|(i, &q)| (cubic && i % 3 != 1) || unit(q))
                }
                TrackValues::Weights(v) => {
                    let width = node
                        .mesh
                        .and_then(|i| bundle.meshes.get(i))
                        .and_then(|mesh| mesh.primitives.first())
                        .map_or(0, |p| p.morphs.len());
                    width > 0
                        && v.len() == count
                        && v.iter()
                            .all(|row| row.len() == width && row.iter().all(|x| x.is_finite()))
                }
            };
            ensure!(
                valid,
                "E_ANIMATION: invalid {} output for node {}",
                t.values.path(),
                t.node
            );
        }
        Ok(())
    }
}

fn quat(q: [f32; 4]) -> DQuat {
    DQuat::from_array(q.map(f64::from))
}
fn unit(q: [f32; 4]) -> bool {
    (quat(q).length_squared() - 1.).abs() <= 1e-4
}
fn finite<const N: usize>(values: &[[f32; N]]) -> bool {
    values.iter().flatten().all(|v| v.is_finite())
}

impl Track {
    fn apply(&self, node: &mut Node, time: f32) -> Result<()> {
        let end = self.times.partition_point(|&key| key <= time);
        let left = end.saturating_sub(1);
        let right = if self.interpolation == Interpolation::Step {
            left
        } else {
            end.min(self.times.len() - 1)
        };
        let dt = f64::from(self.times[right]) - f64::from(self.times[left]);
        let t = if dt == 0. {
            0.
        } else {
            (f64::from(time) - f64::from(self.times[left])) / dt
        };
        let cubic = self.interpolation == Interpolation::CubicSpline;
        let a = if cubic { left * 3 + 1 } else { left };
        let b = if cubic { right * 3 + 1 } else { right };
        let component = |value: &dyn Fn(usize) -> f32| {
            let x = f64::from(value(a));
            let y = f64::from(value(b));
            if a == b {
                x
            } else if cubic {
                let out = f64::from(value(a + 1)) * dt;
                let incoming = f64::from(value(b - 1)) * dt;
                (1. + 2. * t) * (1. - t).powi(2) * x
                    + t * (1. - t).powi(2) * out
                    + (3. - 2. * t) * t * t * y
                    + (t - 1.) * t * t * incoming
            } else {
                x + (y - x) * t
            }
        };
        match &self.values {
            TrackValues::Translation(v) => {
                node.translation = std::array::from_fn(|k| component(&|i| v[i][k]) as f32)
            }
            TrackValues::Scale(v) => {
                node.scale = std::array::from_fn(|k| component(&|i| v[i][k]) as f32)
            }
            TrackValues::Weights(v) => {
                node.weights = (0..v[0].len())
                    .map(|k| component(&|i| v[i][k]) as f32)
                    .collect()
            }
            TrackValues::Rotation(v) => {
                let q = if self.interpolation == Interpolation::Linear {
                    quat(v[a]).normalize().slerp(quat(v[b]).normalize(), t)
                } else {
                    DQuat::from_array(std::array::from_fn(|k| component(&|i| v[i][k])))
                };
                ensure!(
                    q.length_squared() > 1e-24,
                    "E_ANIMATION: vanishing quaternion"
                );
                node.rotation = q.normalize().as_quat().to_array();
            }
        }
        ensure!(
            node.translation
                .iter()
                .chain(&node.scale)
                .chain(&node.weights)
                .chain(&node.rotation)
                .all(|v| v.is_finite()),
            "E_ANIMATION: non-representable sample"
        );
        Ok(())
    }
}

impl Primitive {
    fn validate_targets(&self) -> Result<()> {
        let n = self.positions.len();
        for morph in &self.morphs {
            ensure!(
                !morph.positions.is_empty()
                    || !morph.normals.is_empty()
                    || !morph.tangents.is_empty(),
                "E_MORPH: empty target"
            );
            for (delta, base) in [
                (&morph.positions, n),
                (&morph.normals, self.normals.len()),
                (&morph.tangents, self.tangents.len()),
            ] {
                ensure!(
                    delta.is_empty() || (delta.len() == n && base == n && finite(delta)),
                    "E_MORPH: invalid target attributes"
                );
            }
        }
        if self.influences.is_empty() {
            return Ok(());
        }
        for set in &self.influences {
            ensure!(
                set.joints.len() == n
                    && set.weights.len() == n
                    && set
                        .weights
                        .iter()
                        .flatten()
                        .all(|x| (0.0..=1.0).contains(x)),
                "E_SKIN: invalid influence arrays"
            );
        }
        let mut joints = BTreeSet::new();
        for i in 0..n {
            joints.clear();
            let mut sum = 0.;
            for set in &self.influences {
                for (joint, weight) in set.joints[i].into_iter().zip(set.weights[i]) {
                    ensure!(
                        weight == 0. || joints.insert(joint),
                        "E_SKIN: duplicate positive influence"
                    );
                    sum += f64::from(weight);
                }
            }
            ensure!(
                (sum - 1.).abs() <= 1e-5,
                "E_SKIN: unnormalized total weight at vertex {i}"
            );
        }
        Ok(())
    }
}

impl AssetBundle {
    pub(super) fn validate_motion(&self) -> Result<()> {
        unique(self.skins.iter().map(|s| &s.id))?;
        unique(self.clips.iter().map(|c| &c.id))?;
        for skin in &self.skins {
            let n = skin.joints.len();
            ensure!(
                (1..=65536).contains(&n) && skin.joints.iter().collect::<BTreeSet<_>>().len() == n,
                "E_SKIN: empty, duplicate or excessive joints"
            );
            let mut root = skin.skeleton;
            for &joint in &skin.joints {
                let mut i = joint;
                loop {
                    let node = self.nodes.get(i).context("E_SKIN: invalid joint")?;
                    if root == Some(i) {
                        break;
                    }
                    if let Some(parent) = node.parent {
                        i = parent;
                    } else {
                        ensure!(root.is_none(), "E_SKIN: joints have no common skeleton");
                        root = Some(i);
                        break;
                    }
                }
            }
            let ibm = &skin.inverse_bind_matrices;
            ensure!(
                ibm.is_empty()
                    || (ibm.len() == n
                        && finite(ibm)
                        && ibm
                            .iter()
                            .all(|m| [m[3], m[7], m[11], m[15]] == [0., 0., 0., 1.])),
                "E_SKIN: invalid inverse bind matrices"
            );
        }
        for mesh in &self.meshes {
            let first = mesh.primitives.first().context("E_MESH: empty mesh")?;
            for p in &mesh.primitives {
                ensure!(
                    p.morphs.len() == first.morphs.len(),
                    "E_MORPH: inconsistent target count"
                );
                p.validate_targets()?;
            }
        }
        let mut bindings = BTreeSet::new();
        for node in &self.nodes {
            let Some(i) = node.mesh else {
                ensure!(
                    node.skin.is_none() && node.weights.is_empty(),
                    "E_REFERENCE: skin or morph without mesh"
                );
                continue;
            };
            let mesh = self.meshes.get(i).context("E_REFERENCE: mesh")?;
            ensure!(
                node.weights.is_empty()
                    || (node.weights.len() == mesh.primitives[0].morphs.len()
                        && node.weights.iter().all(|v| v.is_finite())),
                "E_MORPH: invalid default weights"
            );
            if !bindings.insert((i, node.skin)) {
                continue;
            }
            let skin = node
                .skin
                .map(|j| self.skins.get(j).context("E_REFERENCE: skin"))
                .transpose()?;
            for p in &mesh.primitives {
                ensure!(
                    skin.is_none() == p.influences.is_empty(),
                    "E_SKIN: mesh binding and influences disagree"
                );
                if let Some(skin) = skin {
                    ensure!(
                        p.influences
                            .iter()
                            .flat_map(|set| &set.joints)
                            .flatten()
                            .all(|&j| usize::from(j) < skin.joints.len()),
                        "E_SKIN: joint index out of range"
                    );
                }
            }
        }
        for clip in &self.clips {
            clip.validate(self)?;
        }
        Ok(())
    }

    /// Sample independent tracks in seconds. Times outside a track clamp to
    /// its first or last key. The immutable rest nodes are unchanged.
    pub fn sample(&self, clip: usize, time: f32) -> Result<Vec<Node>> {
        ensure!(time.is_finite(), "E_ANIMATION: non-finite time");
        let clip = self.clips.get(clip).context("E_REFERENCE: clip")?;
        clip.validate(self)?;
        let mut pose = self.nodes.clone();
        for track in &clip.tracks {
            track.apply(&mut pose[track.node], time)?;
        }
        Ok(pose)
    }

    pub(super) fn pose_matrices(&self, nodes: &[Node]) -> Result<Vec<DMat4>> {
        ensure!(
            nodes.len() == self.nodes.len() && nodes.len() <= 100_000,
            "E_POSE: node count"
        );
        let mut children = vec![vec![]; nodes.len()];
        let mut stack = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let bind = &self.nodes[i];
            ensure!(
                node.id == bind.id
                    && node.parent == bind.parent
                    && node.mesh == bind.mesh
                    && node.skin == bind.skin,
                "E_POSE: identity or binding changed"
            );
            if let Some(parent) = node.parent {
                children
                    .get_mut(parent)
                    .context("E_REFERENCE: parent")?
                    .push(i);
            } else {
                stack.push((i, DMat4::IDENTITY, 1));
            }
        }
        let mut worlds = vec![DMat4::IDENTITY; nodes.len()];
        let mut visited = 0;
        while let Some((i, parent, depth)) = stack.pop() {
            ensure!(depth <= 256, "E_LIMIT: hierarchy depth");
            let node = &nodes[i];
            ensure!(unit(node.rotation), "E_TRANSFORM: unit rotation required");
            let world = parent
                * DMat4::from_scale_rotation_translation(
                    DVec3::from_array(node.scale.map(f64::from)),
                    quat(node.rotation).normalize(),
                    DVec3::from_array(node.translation.map(f64::from)),
                );
            ensure!(
                world.as_mat4().is_finite(),
                "E_TRANSFORM: non-representable matrix"
            );
            worlds[i] = world;
            visited += 1;
            stack.extend(children[i].iter().map(|&j| (j, world, depth + 1)));
        }
        ensure!(visited == nodes.len(), "E_CYCLE: parent hierarchy");
        Ok(worlds)
    }

    /// Column-major world transforms in source node order.
    pub fn world_matrices(&self, nodes: &[Node]) -> Result<Vec<[f32; 16]>> {
        Ok(self
            .pose_matrices(nodes)?
            .into_iter()
            .map(|m| m.as_mat4().to_cols_array())
            .collect())
    }

    pub(super) fn visit_positions(
        &self,
        world: &[DMat4],
        idx: usize,
        node: &Node,
        p: &Primitive,
        mut visit: impl FnMut([f32; 3]) -> Result<()>,
    ) -> Result<()> {
        let palette = node.skin.map(|s| {
            let skin = &self.skins[s];
            skin.joints
                .iter()
                .enumerate()
                .map(|(i, &joint)| {
                    let bind = skin
                        .inverse_bind_matrices
                        .get(i)
                        .map(|m| DMat4::from_cols_array(&m.map(f64::from)))
                        .unwrap_or(DMat4::IDENTITY);
                    world[joint] * bind
                })
                .collect::<Vec<_>>()
        });
        ensure!(
            node.weights.is_empty() || node.weights.len() == p.morphs.len(),
            "E_MORPH: pose weights"
        );
        for (i, pos) in p.positions.iter().enumerate() {
            let mut position = DVec3::from_array(pos.map(f64::from));
            for (&weight, target) in node.weights.iter().zip(&p.morphs) {
                if let Some(delta) = target.positions.get(i) {
                    position += DVec3::from_array(delta.map(f64::from)) * f64::from(weight);
                }
            }
            let global = if let Some(joints) = &palette {
                let mut result = DVec3::ZERO;
                for set in &p.influences {
                    for (joint, weight) in set.joints[i].into_iter().zip(set.weights[i]) {
                        if weight != 0. {
                            result += joints[usize::from(joint)].transform_point3(position)
                                * f64::from(weight);
                        }
                    }
                }
                result
            } else {
                world[idx].transform_point3(position)
            };
            ensure!(global.as_vec3().is_finite(), "E_POSE: position overflow");
            visit(global.as_vec3().to_array())?;
        }
        Ok(())
    }

    /// CPU reference in world space, applying morphs before every influence.
    pub fn deformed_positions(
        &self,
        nodes: &[Node],
        node: usize,
        primitive: usize,
    ) -> Result<Vec<[f32; 3]>> {
        let world = self.pose_matrices(nodes)?;
        self.validate_motion()?;
        let n = nodes.get(node).context("E_REFERENCE: pose node")?;
        let p = n
            .mesh
            .and_then(|i| self.meshes.get(i))
            .and_then(|m| m.primitives.get(primitive))
            .context("E_REFERENCE: primitive")?;
        let mut out = Vec::with_capacity(p.positions.len());
        self.visit_positions(&world, node, n, p, |point| {
            out.push(point);
            Ok(())
        })?;
        Ok(out)
    }
}
