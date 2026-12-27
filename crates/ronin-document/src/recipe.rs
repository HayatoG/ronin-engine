//! Metric, declarative modeling recipes. Vectors are local to the parent.
//! Scalars accept literals, parameter names, or an affine expression over a
//! parameter or an already evaluated part. No script evaluation is involved.
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_NODES: usize = 100_000;
const MAX_PROFILE_POINTS: usize = 1_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    /// Omit zero so existing version-one imports retain their content revision.
    #[serde(default, skip_serializing_if = "is_initial_generation")]
    pub generation: u64,
    #[serde(default)]
    pub parameters: BTreeMap<String, f32>,
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub materials: BTreeMap<String, [f32; 4]>,
    pub nodes: BTreeMap<String, Node>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub clips: BTreeMap<String, Vec<Channel>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub surfaces: BTreeMap<String, ronin_asset::pbr::Surface>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modifiers: BTreeMap<String, Vec<Modifier>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub id: String,
    pub parent: Option<String>,
    pub kind: String,
    pub size: [f32; 3],
    pub pivot: [f32; 3],
    pub offset: [f32; 3],
    pub rotation: [f32; 4],
    pub material: String,
    pub color: [f32; 4],
    pub segments: usize,
    pub profile: Vec<[f32; 2]>,
    pub mirror: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub kind: Option<String>,
    /// Reuse another part's local geometry and material, with an independent transform.
    pub instance: Option<String>,
    pub parent: Option<String>,
    pub size: Option<[Scalar; 3]>,
    pub pivot: Option<[Scalar; 3]>,
    pub offset: Option<[Scalar; 3]>,
    pub rotation: Option<[f32; 4]>,
    pub material: Option<String>,
    pub segments: Option<usize>,
    pub profile: Option<Vec<[f32; 2]>>,
    pub mirror: Option<bool>,
    pub array: Option<Array>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Array {
    Linear {
        count: usize,
        step: [Scalar; 3],
    },
    /// Positive right-handed Y rotation around a point in the parent frame.
    Radial {
        count: usize,
        center: [Scalar; 3],
        step_rad: f32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Scalar {
    Value(f32),
    Parameter(String),
    Affine {
        parameter: String,
        #[serde(default = "one")]
        factor: f32,
        #[serde(default)]
        add: f32,
    },
    Reference {
        part: String,
        field: Field,
        #[schemars(range(max = 2))]
        axis: usize,
        #[serde(default = "one")]
        factor: f32,
        #[serde(default)]
        add: f32,
    },
}
fn is_initial_generation(generation: &u64) -> bool {
    *generation == 0
}

fn one() -> f32 {
    1.
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Size,
    Pivot,
    Offset,
}

type Output = BTreeMap<String, Part>;

impl Scalar {
    fn resolve(&self, recipe: &Recipe, parts: &Output) -> Result<f32> {
        let param = |key: &str| {
            recipe
                .parameters
                .get(key)
                .copied()
                .with_context(|| format!("E_PARAMETER: {key}"))
        };
        let value = match self {
            Self::Value(v) => *v,
            Self::Parameter(name) => param(name)?,
            Self::Affine {
                parameter,
                factor,
                add,
            } => param(parameter)? * factor + add,
            Self::Reference {
                part,
                field,
                axis,
                factor,
                add,
            } => {
                let source = parts
                    .get(part)
                    .with_context(|| format!("E_DEPENDENCY: {part}"))?;
                let vector = match field {
                    Field::Size => source.size,
                    Field::Pivot => source.pivot,
                    Field::Offset => source.offset,
                };
                *vector.get(*axis).context("E_AXIS: expected 0..2")? * factor + add
            }
        };
        ensure!(value.is_finite(), "E_RECIPE: non-finite expression");
        Ok(value)
    }
}

impl Node {
    fn dependencies(&self) -> BTreeSet<&str> {
        let mut ids: BTreeSet<&str> = self
            .parent
            .iter()
            .chain(&self.instance)
            .map(String::as_str)
            .collect();
        let array = match &self.array {
            Some(Array::Linear { step, .. }) => Some(step),
            Some(Array::Radial { center, .. }) => Some(center),
            None => None,
        };
        for scalar in [
            self.pivot.as_ref(),
            self.offset.as_ref(),
            self.size.as_ref(),
            array,
        ]
        .into_iter()
        .flatten()
        .flatten()
        {
            if let Scalar::Reference { part, .. } = scalar {
                ids.insert(part);
            }
        }
        ids
    }

    fn count(&self) -> usize {
        match self.array {
            Some(Array::Linear { count, .. } | Array::Radial { count, .. }) => count,
            None => 1,
        }
    }
}

fn vector(v: &[Scalar; 3], recipe: &Recipe, parts: &Output) -> Result<[f32; 3]> {
    Ok([
        v[0].resolve(recipe, parts)?,
        v[1].resolve(recipe, parts)?,
        v[2].resolve(recipe, parts)?,
    ])
}

impl Recipe {
    pub fn revision(&self) -> Result<String> {
        let mut hash = blake3::Hasher::new();
        serde_json::to_writer(&mut hash, &("ronin-forge-recipe-v1", self))?;
        Ok(format!("rev_{}", hash.finalize().to_hex()))
    }

    /// Kahn's algorithm with ordered ties and an explicit cycle trace.
    fn order(&self) -> Result<Vec<&str>> {
        ensure!(
            self.schema_version == 1,
            "E_VERSION: expected recipe version 1"
        );
        ensure!(
            !self.nodes.is_empty() && self.nodes.len() <= MAX_NODES,
            "E_LIMIT: recipe node count"
        );
        ensure!(
            self.parameters.values().all(|v| v.is_finite()),
            "E_PARAMETER: non-finite value"
        );
        for (id, color) in &self.materials {
            ensure!(
                !id.trim().is_empty()
                    && id.len() <= 256
                    && color.iter().all(|c| (0.0..=1.0).contains(c)),
                "E_MATERIAL: invalid linear RGBA for {id}"
            );
        }
        let mut remaining = BTreeMap::new();
        let mut consumers = BTreeMap::<&str, Vec<&str>>::new();
        let mut ready = BTreeSet::new();
        let mut count = 0usize;
        for (key, node) in &self.nodes {
            let id = key.as_str();
            ensure!(
                !id.trim().is_empty() && id.len() <= 256 && !id.contains('#'),
                "E_ID: bad node ID {id}"
            );
            ensure!(
                node.count() > 0 && node.count() <= MAX_NODES - count,
                "E_LIMIT: array count {id}"
            );
            count += node.count();
            let deps = node.dependencies();
            if deps.is_empty() {
                ready.insert(id);
            }
            for &dep in &deps {
                ensure!(self.nodes.contains_key(dep), "E_DEPENDENCY: {id} -> {dep}");
                consumers.entry(dep).or_default().push(id);
            }
            remaining.insert(id, deps);
        }
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut depth = BTreeMap::new();
        while let Some(id) = ready.pop_first() {
            let level = depth.get(id).copied().unwrap_or(1usize);
            ensure!(level <= 256, "E_LIMIT: dependency depth at {id}");
            order.push(id);
            remaining.remove(id);
            for &child in consumers.get(id).into_iter().flatten() {
                let longest = depth.entry(child).or_insert(1);
                *longest = (*longest).max(level + 1);
                let deps = remaining
                    .get_mut(child)
                    .context("E_DEPENDENCY: duplicate output")?;
                deps.remove(id);
                if deps.is_empty() {
                    ready.insert(child);
                }
            }
        }
        if let Some((&first, _)) = remaining.first_key_value() {
            let mut visited = BTreeMap::new();
            let mut path = Vec::new();
            let mut next = first;
            loop {
                if let Some(start) = visited.insert(next, path.len()) {
                    path.push(next);
                    bail!("E_CYCLE: {}", path[start..].join(" -> "));
                }
                path.push(next);
                next = remaining[next]
                    .first()
                    .context("E_DEPENDENCY: missing edge")?;
            }
        }
        Ok(order)
    }

    fn part(&self, id: &str, node: &Node, parts: &Output) -> Result<Part> {
        ensure!(
            node.kind.is_some() != node.instance.is_some(),
            "E_RECIPE: {id} needs kind or instance"
        );
        let source = node.instance.as_ref().and_then(|s| parts.get(s));
        let kind = node
            .kind
            .as_deref()
            .or_else(|| source.map(|p| p.kind.as_str()))
            .context("E_KIND")?;
        ensure!(
            matches!(
                kind,
                "box" | "plane" | "cylinder" | "sphere" | "profile.extrude" | "group"
            ),
            "E_KIND: unsupported {kind}"
        );
        ensure!(
            source.is_none()
                || (node.size.is_none()
                    && node.offset.is_none()
                    && node.profile.is_none()
                    && node.segments.is_none()
                    && kind != "group"),
            "E_INSTANCE: {id} cannot override source geometry or instance a group"
        );
        let resolve = |v: &Option<[Scalar; 3]>, fallback| -> Result<[f32; 3]> {
            match v {
                Some(v) => vector(v, self, parts),
                None => Ok(fallback),
            }
        };
        let size = resolve(&node.size, source.map_or([1.; 3], |p| p.size))?;
        ensure!(size.iter().all(|v| *v > 0.), "E_SIZE: {id}");
        let rotation = node.rotation.unwrap_or([0., 0., 0., 1.]);
        let norm = rotation.iter().map(|x| x * x).sum::<f32>();
        ensure!(
            (norm - 1.).abs() <= 1e-5,
            "E_ROTATION: {id} must use a unit quaternion"
        );
        let material = node
            .material
            .as_deref()
            .or_else(|| source.map(|p| p.material.as_str()))
            .unwrap_or("default");
        let color = match self.materials.get(material) {
            Some(c) => *c,
            None if material == "default" => [0.7, 0.7, 0.7, 1.],
            None => bail!("E_MATERIAL: {id} -> {material}"),
        };
        let segments = node
            .segments
            .unwrap_or_else(|| source.map_or(16, |p| p.segments));
        ensure!((3..=1024).contains(&segments), "E_LIMIT: segments for {id}");
        let profile = node
            .profile
            .as_deref()
            .or_else(|| source.map(|p| p.profile.as_slice()))
            .unwrap_or_default();
        ensure!(
            if kind == "profile.extrude" {
                (3..=4096).contains(&profile.len())
            } else {
                profile.is_empty()
            },
            "E_PROFILE: shape and profile mismatch at {id}"
        );
        ensure!(
            profile.iter().flatten().all(|c| c.is_finite()),
            "E_PROFILE: {id} contains undefined coordinates"
        );
        Ok(Part {
            id: id.to_owned(),
            parent: node.parent.clone(),
            kind: kind.to_owned(),
            size,
            pivot: resolve(&node.pivot, [0.; 3])?,
            offset: resolve(&node.offset, source.map_or([0.; 3], |p| p.offset))?,
            rotation,
            material: material.to_owned(),
            color,
            segments,
            profile: profile.to_vec(),
            mirror: node
                .mirror
                .unwrap_or_else(|| source.is_some_and(|p| p.mirror)),
        })
    }

    pub fn evaluate(&self) -> Result<Vec<Part>> {
        let mut parts = Output::new();
        let mut order = Vec::new();
        let mut points = 0usize;
        for id in self.order()? {
            let node = &self.nodes[id];
            let base = self.part(id, node, &parts)?;
            let added = base
                .profile
                .len()
                .checked_mul(node.count())
                .context("E_LIMIT: profile overflow")?;
            ensure!(
                added <= MAX_PROFILE_POINTS - points,
                "E_LIMIT: expanded profile count"
            );
            points += added;
            if let Some(array) = &node.array {
                let (delta, angle) = match array {
                    Array::Linear { step, .. } => (vector(step, self, &parts)?, None),
                    Array::Radial {
                        center, step_rad, ..
                    } => {
                        ensure!(step_rad.is_finite(), "E_ROTATION: non-finite radial step");
                        (vector(center, self, &parts)?, Some(*step_rad))
                    }
                };
                for i in 1..node.count() {
                    let mut copy = base.clone();
                    copy.id = format!("{id}#{i}");
                    if let Some(step) = angle {
                        let radians = step * i as f32;
                        let (s, c) = radians.sin_cos();
                        let x = base.pivot[0] - delta[0];
                        let z = base.pivot[2] - delta[2];
                        copy.pivot[0] = delta[0] + x * c + z * s;
                        copy.pivot[2] = delta[2] - x * s + z * c;
                        let (s, c) = (radians * 0.5).sin_cos();
                        let [x, y, z, w] = base.rotation;
                        copy.rotation =
                            [c * x + s * z, c * y + s * w, c * z - s * x, c * w - s * y];
                    } else {
                        for (v, d) in copy.pivot.iter_mut().zip(delta) {
                            *v += d * i as f32;
                        }
                    }
                    ensure!(
                        copy.pivot
                            .iter()
                            .chain(&copy.rotation)
                            .all(|p| p.is_finite()),
                        "E_LIMIT: array {id}"
                    );
                    parts.insert(copy.id.clone(), copy);
                }
            }
            order.push(id.to_owned());
            order.extend((1..node.count()).map(|i| format!("{id}#{i}")));
            parts.insert(base.id.clone(), base);
        }
        order
            .into_iter()
            .map(|id| parts.remove(&id).context("E_DEPENDENCY: missing output"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const CHEST: &str = include_str!("../../../examples/chest/chest.forge.json");
    const DOOR: &str = include_str!("../../../examples/door/door.forge.json");
    const NARROW: &str = include_str!("../../../examples/door/narrow.forge.json");

    fn get<'a>(parts: &'a [Part], name: &str) -> &'a Part {
        parts.iter().find(|p| p.id == name).unwrap()
    }

    #[test]
    fn width_drives_lid_and_hinges_but_not_latch() -> Result<()> {
        let mut recipe: Recipe = serde_json::from_str(CHEST)?;
        let original = recipe.evaluate()?;
        let before = recipe.revision()?;
        recipe.parameters.insert("width_m".into(), 1.6);
        let wider = recipe.evaluate()?;
        assert_ne!(recipe.revision()?, before);
        assert_eq!(wider, recipe.evaluate()?);
        assert_eq!(get(&wider, "latch"), get(&original, "latch"));
        assert!(get(&wider, "lid").size[0] > get(&original, "lid").size[0]);
        for name in ["hinge_left", "hinge_right"] {
            let hinge = get(&wider, name);
            assert!(hinge.pivot[0].abs() > get(&original, name).pivot[0].abs());
            assert_eq!(hinge.pivot[1..], get(&wider, "lid").pivot[1..]);
        }
        recipe.parameters.insert("lid_thickness_m".into(), 0.15);
        let taller = recipe.evaluate()?;
        for (old, new) in wider.iter().zip(&taller) {
            if old.id != "lid" && old.parent.as_deref() != Some("lid") {
                assert_eq!(old, new);
            }
        }
        assert_ne!(get(&wider, "lid"), get(&taller, "lid"));
        Ok(())
    }

    #[test]
    fn open_gate_and_its_details_stay_out_of_the_aperture() -> Result<()> {
        let mut door: Recipe = serde_json::from_str(DOOR)?;
        let narrow: Recipe = serde_json::from_str(NARROW)?;
        for recipe in [&door, &narrow] {
            let parts = recipe.evaluate()?;
            let left = get(&parts, "pillar_left");
            let right = get(&parts, "pillar_right");
            let lintel = get(&parts, "lintel");
            let clear =
                (right.pivot[0] - right.size[0] * 0.5) - (left.pivot[0] + left.size[0] * 0.5);
            assert!((clear - recipe.parameters["clear_width_m"]).abs() < 1e-6);
            assert!((lintel.pivot[1] - lintel.size[1] * 0.5 - 2.3).abs() < 1e-6);
            let gate = get(&parts, "gate");
            assert_eq!(gate.size[2], 0.04);
            assert_eq!(gate.pivot[2], 0.);
            // At +90° around Y the greatest local z becomes the greatest x.
            let max_x = gate.pivot[0] + gate.offset[2] + 0.5 * gate.size[2];
            assert!(max_x <= -0.5 * clear + 1e-6);
            for p in parts.iter().filter(|p| p.parent.as_deref() == Some("gate")) {
                let max_x = gate.pivot[0] + p.pivot[2] + p.offset[2] + p.size[2] * 0.5;
                assert!(max_x <= -0.5 * clear + 1e-6);
            }
        }
        door.parameters.insert("clear_width_m".into(), 0.65);
        assert_eq!(door.revision()?, narrow.revision()?);
        Ok(())
    }

    fn parse(nodes: serde_json::Value) -> Result<Recipe> {
        Ok(serde_json::from_value(
            json!({"schema_version":1,"nodes":nodes}),
        )?)
    }

    #[test]
    fn sorted_graph_groups_instances_and_both_arrays() -> Result<()> {
        let input = parse(json!({
            "stud":{"instance":"post","parent":"assembly","pivot":[1,0,0],"mirror":true,
                "array":{"kind":"radial","count":4,"center":[0,0,0],"step_rad":std::f32::consts::FRAC_PI_2}},
            "post":{"kind":"cylinder","size":[0.1,0.5,0.1],"parent":"assembly",
                "array":{"kind":"linear","count":3,"step":[0,2,0]}},
            "assembly":{"kind":"group"}
        }))?;
        let parts = input.evaluate()?;
        assert_eq!(
            parts.iter().map(|p| &p.id).collect::<Vec<_>>(),
            [
                "assembly", "post", "post#1", "post#2", "stud", "stud#1", "stud#2", "stud#3"
            ]
        );
        assert_eq!(get(&parts, "post#2").pivot, [0., 4., 0.]);
        let radial = get(&parts, "stud#1");
        assert!(radial.mirror);
        assert_eq!(radial.size, get(&parts, "post").size);
        assert!(radial.pivot[0].abs() < 1e-6 && (radial.pivot[2] + 1.).abs() < 1e-6);
        assert!((radial.rotation[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        let roundtrip: Recipe = serde_json::from_slice(&serde_json::to_vec(&input)?)?;
        assert_eq!(roundtrip.revision()?, input.revision()?);
        Ok(())
    }

    #[test]
    fn cycles_include_cross_field_reference_path_and_invalid_inputs_fail() -> Result<()> {
        let cyclic = parse(json!({"a":{"kind":"box","parent":"b"},
            "b":{"instance":"c"},"c":{"kind":"box","pivot":[{"part":"a","field":"offset","axis":1},0,0]}}))?;
        assert_eq!(
            cyclic.evaluate().unwrap_err().to_string(),
            "E_CYCLE: a -> b -> c -> a"
        );
        for (input, failure) in [
            (
                json!({"a":{"kind":"box","array":{"kind":"linear","count":100001,"step":[1,0,0]}}}),
                "E_LIMIT",
            ),
            (
                json!({"a":{"kind":"box","parent":"missing"}}),
                "E_DEPENDENCY",
            ),
            (
                json!({"a":{"kind":"sphere","size":["missing",1,1]}}),
                "E_PARAMETER",
            ),
            (json!({"a":{"kind":"plane","size":[-1,1,1]}}), "E_SIZE"),
            (
                json!({"a":{"kind":"group"},"b":{"instance":"a"}}),
                "E_INSTANCE",
            ),
        ] {
            assert!(
                parse(input)?
                    .evaluate()
                    .unwrap_err()
                    .to_string()
                    .starts_with(failure)
            );
        }
        assert!(parse(json!({"a":{"kind":"box","script":"no"}})).is_err());
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum Selection {
    Faces { indices: Vec<usize> },
    Edge { vertices: [usize; 2] },
    Material { name: String },
    Component { face: usize },
    Region { min: [f32; 3], max: [f32; 3] },
    Normal { axis: [f32; 3], cos_min: f32 },
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Modifier {
    ProjectUv {
        mode: String,
        expected: usize,
        #[serde(default)]
        exclusive: bool,
    },
    ExtrudeFaces {
        selection: Selection,
        expected: usize,
        distance: f32,
    },
    Inset {
        selection: Selection,
        expected: usize,
        distance: f32,
    },
    BevelEdges {
        edges: Vec<[usize; 2]>,
        expected: usize,
        distance: f32,
    },
    Cut {
        normal: [f32; 3],
        offset: f32,
        expected: usize,
    },
    AssignMaterial {
        selection: Selection,
        expected: usize,
        material: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub target: String,
    pub times: Vec<f32>,
    #[serde(default)]
    pub interpolation: Curve,
    pub values: Keys,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Curve {
    Step,
    #[default]
    Linear,
    #[serde(rename = "CUBICSPLINE")]
    CubicSpline,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Keys {
    Translation(Vec<[f32; 3]>),
    Rotation(Vec<[f32; 4]>),
    Scale(Vec<[f32; 3]>),
    Weights(Vec<Vec<f32>>),
}
