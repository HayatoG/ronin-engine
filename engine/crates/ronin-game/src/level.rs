//! Courtyard collision. An ECS instance places the entire asset. Each rigid
//! shape then follows its own node, including children of animated pivots.
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Quat, Vec3};
use ronin_asset::{AssetBundle, collision::Shape};
use ronin_assets::PreparedAsset;
use ronin_physics::{Motion, Physics};
use ronin_world::World;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy)]
struct Obb {
    center: Vec3,
    half: Vec3,
    rotation: Quat,
}

impl Obb {
    fn place(matrix: Mat4, local: Vec3, half: Vec3) -> Result<Self> {
        let linear = Mat3::from_mat4(matrix);
        let scale = Vec3::new(
            linear.x_axis.length(),
            linear.y_axis.length(),
            linear.z_axis.length(),
        );
        let center = matrix.transform_point3(local);
        let half = half * scale;
        ensure!(
            center.is_finite() && half.is_finite() && half.min_element() > 0.,
            "E_COLLIDER: invalid world dimensions"
        );
        let mut basis = linear * Mat3::from_diagonal(scale.recip());
        // A reflection does not change a centred box. Keep the reflected
        // offset, then choose a proper rotation for the symmetric solid.
        if basis.determinant() < 0. {
            basis.x_axis = -basis.x_axis;
        }
        ensure!(
            (basis.transpose() * basis).abs_diff_eq(Mat3::IDENTITY, 1e-5),
            "E_COLLIDER: a sheared solid cannot be represented by a rigid box"
        );
        Ok(Self {
            center,
            half,
            rotation: Quat::from_mat3(&basis).normalize(),
        })
    }

    fn radius(self, axis: Vec3) -> f32 {
        (self.rotation.conjugate() * axis).abs().dot(self.half)
    }
}

struct Part {
    id: String,
    node: usize,
    center: Vec3,
    half: Vec3,
    initial_half: Vec3,
}

struct Animation {
    gate: bool,
    instance: Mat4,
    bundle: Arc<AssetBundle>,
    clip: usize,
    phase: f32,
    parts: Vec<Part>,
}

impl Animation {
    fn pose(&self, phase: f32) -> Result<Vec<[f32; 16]>> {
        Ok(ronin_animation::Pose::sample(&self.bundle, self.clip, phase)?.matrices)
    }
    fn moves(&self, node: usize) -> bool {
        let mut next = Some(node);
        while let Some(index) = next {
            if self.bundle.clips[self.clip]
                .tracks
                .iter()
                .any(|track| track.node == index)
            {
                return true;
            }
            next = self.bundle.nodes[index].parent;
        }
        false
    }
}

pub struct Level {
    pub(crate) anchors: super::live::Anchors,
    physics: Physics,
    animations: Vec<Animation>,
    owners: BTreeMap<String, String>,
    width: f32,
}

impl Level {
    /// Prepare a private collision world at an already committed pose.
    /// Rebuild the broad phase without moving the character or advancing gameplay.
    pub fn restore_pose(&mut self, state: &super::Progress) -> Result<()> {
        self.physics
            .restore_vertical_velocity(state.vertical_velocity)?;
        self.synchronize(state.gate_phase(), state.lid_phase())
    }

    pub fn collider_pose(&self, id: &str) -> Result<ronin_physics::BodyPose> {
        self.physics.body_pose(id)
    }

    pub fn cast_ray(&self, from: [f32; 3], to: [f32; 3]) -> Result<Option<ronin_physics::Hit>> {
        self.physics
            .ray_filtered(from, to, ronin_physics::Layers::default())
    }

    fn synchronize(&mut self, gate_phase: f32, lid_phase: f32) -> Result<()> {
        ensure!(
            [gate_phase, lid_phase]
                .into_iter()
                .all(|p| (0.0..=1.).contains(&p)),
            "E_ANIMATION: expected normalized opening phases"
        );
        let target = |a: &Animation| if a.gate { gate_phase } else { lid_phase };
        let mut updates = Vec::new();
        for a in &self.animations {
            let phase = target(a);
            if phase == a.phase {
                continue;
            }
            let pose = a.pose(phase)?;
            for part in &a.parts {
                let matrix = a.instance * Mat4::from_cols_array(&pose[part.node]);
                let shape = Obb::place(matrix, part.center, part.half)?;
                ensure!(
                    shape.half.abs_diff_eq(part.initial_half, 1e-5),
                    "E_COLLIDER: animated box changes size on {}",
                    part.id
                );
                updates.push((&part.id, shape));
            }
        }
        for (id, shape) in updates {
            self.physics
                .set_box(id, shape.center.to_array(), shape.rotation.to_array())?;
        }
        self.physics.step()?;
        for a in &mut self.animations {
            a.phase = target(a);
        }
        Ok(())
    }

    pub fn new(world: &World, assets: &BTreeMap<String, PreparedAsset>) -> Result<Self> {
        let mut level = Self {
            anchors: Default::default(),
            physics: Physics::default(),
            animations: vec![],
            owners: BTreeMap::new(),
            width: 0.,
        };
        for id in world.query("Collider")? {
            if id.0 == "player" || world.component(&id, "Collider")?["source"] != "asset" {
                continue;
            }
            let name = world.component(&id, "Renderable")?["asset"]
                .as_str()
                .context("E_REFERENCE: collider asset")?;
            let asset = assets
                .get(name)
                .with_context(|| format!("E_REFERENCE: missing collider asset {name}"))?;
            ensure!(
                !asset.bundle.colliders.is_empty(),
                "E_COLLIDER: no shapes for {name}"
            );
            let instance = world.global(&id)?;
            if id.0 == "ground" && name == "floor" {
                level.floor(instance, asset)?;
                continue;
            }
            let clip = if matches!(id.0.as_str(), "gate_frame" | "reward_chest") {
                let name = world.component(&id, "Animator")?["clip"]
                    .as_str()
                    .context("E_REFERENCE: opening animation")?;
                let clip = asset
                    .bundle
                    .clips
                    .iter()
                    .position(|c| c.id == name)
                    .with_context(|| format!("E_REFERENCE: {id} clip {name}"))?;
                Some(Animation {
                    gate: id.0 == "gate_frame",
                    instance,
                    bundle: Arc::clone(&asset.bundle),
                    clip,
                    phase: 0.,
                    parts: vec![],
                })
            } else {
                None
            };
            level.add_asset(&id.0, instance, asset, clip)?;
        }
        if !world.contains(&"ground".into()) && world.contains(&"player".into()) {
            level.physics.add_box(
                "ground/default",
                [0., -0.1, 0.],
                [25., 0.1, 25.],
                [0., 0., 0., 1.],
                false,
            )?;
        }
        Ok(level)
    }

    fn insert(&mut self, owner: &str, id: &str, shape: Obb, moving: bool) -> Result<()> {
        self.physics.add_box(
            id,
            shape.center.to_array(),
            shape.half.to_array(),
            shape.rotation.to_array(),
            moving,
        )?;
        self.owners.insert(id.to_owned(), owner.to_owned());
        Ok(())
    }

    fn add_asset(
        &mut self,
        id: &str,
        instance: Mat4,
        asset: &PreparedAsset,
        mut animation: Option<Animation>,
    ) -> Result<()> {
        let initial = animation.as_ref().map(|a| a.pose(0.)).transpose()?;
        let matrices = initial.as_deref().unwrap_or(&asset.cpu.rest_world);
        let mut pillars = [None, None];
        for collider in &asset.bundle.colliders {
            let node = collider.node;
            let name = &asset.bundle.nodes[node].id;
            let key = format!("{id}/{name}");
            let Shape::Box {
                center,
                half_extents,
            } = &collider.shape
            else {
                anyhow::bail!("E_COLLIDER: expected a box on {key}")
            };
            let center = Vec3::from_array(*center);
            let half = Vec3::from_array(*half_extents);
            let shape = Obb::place(
                instance * Mat4::from_cols_array(&matrices[node]),
                center,
                half,
            )
            .with_context(|| format!("E_COLLIDER: {key}"))?;
            let moving = animation.as_ref().is_some_and(|a| a.moves(node));
            self.insert(id, &key, shape, moving)?;
            if id == "gate_frame" && !moving {
                match name.as_str() {
                    "pillar_left" => pillars[0] = Some(shape),
                    "pillar_right" => pillars[1] = Some(shape),
                    _ => {}
                }
            }
            if let Some(controller) = animation.as_mut().filter(|_| moving) {
                controller.parts.push(Part {
                    id: key,
                    node,
                    center,
                    half,
                    initial_half: shape.half,
                });
            }
        }
        if id == "gate_frame" {
            let [Some(left), Some(right)] = pillars else {
                anyhow::bail!("E_COLLIDER: both fixed gate pillars required")
            };
            let axis = instance
                .transform_vector3(Vec3::X)
                .try_normalize()
                .context("E_TRANSFORM: gate axis")?;
            let width = (right.center - left.center).dot(axis).abs()
                - left.radius(axis)
                - right.radius(axis);
            ensure!(
                width.is_finite() && width > 0.,
                "E_COLLIDER: invalid gate opening"
            );
            self.width = width;
        }
        if let Some(controller) = animation {
            ensure!(
                !controller.parts.is_empty(),
                "E_COLLIDER: no animated shapes on {id}"
            );
            self.animations.push(controller);
        }
        Ok(())
    }

    /// The paved floor is a plane for the capsule. Project its base and
    /// tiles to one slab, closing only the decorative joints between tiles.
    /// Rim inner faces coincide with the floor bounds, including X = ±6 m.
    fn floor(&mut self, instance: Mat4, asset: &PreparedAsset) -> Result<()> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for item in &asset.cpu.colliders {
            min = min.min(item.rest_bounds.min.into());
            max = max.max(item.rest_bounds.max.into());
        }
        let center = (max + min) * 0.5;
        let half = (max - min) * 0.5;
        self.insert(
            "ground",
            "ground/surface",
            Obb::place(instance, center, half)?,
            false,
        )?;
        let thickness = 0.1;
        for (side, axis, sign) in [
            ("west", 0, -1.),
            ("east", 0, 1.),
            ("north", 2, -1.),
            ("south", 2, 1.),
        ] {
            let mut position = Vec3::new(center.x, max.y + 1.5, center.z);
            position[axis] += sign * (half[axis] + thickness);
            let mut extent = Vec3::new(half.x + thickness, 1.5, half.z + thickness);
            extent[axis] = thickness;
            self.insert(
                "boundary",
                &format!("boundary/{side}"),
                Obb::place(instance, position, extent)?,
                false,
            )?;
        }
        Ok(())
    }

    /// Clear width between the two stationary jambs along the gate's own X axis.
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn move_player(
        &mut self,
        feet: [f32; 3],
        delta: [f32; 3],
        gate_phase: f32,
        lid_phase: f32,
    ) -> Result<Motion> {
        ensure!(
            feet.into_iter().all(|value| value.abs() <= 1e6)
                && Vec3::from_array(delta).length() <= 100.,
            "E_INPUT: invalid physics position or displacement"
        );
        self.synchronize(gate_phase, lid_phase)?;
        self.physics.walk(feet, delta)
    }

    pub fn camera_eye(&self, anchor: Vec3, desired: Vec3) -> Result<Vec3> {
        let length = self
            .physics
            .camera_limit(anchor.to_array(), desired.to_array(), 0.145)?;
        Ok(anchor + (desired - anchor).normalize_or_zero() * length)
    }

    pub fn visible(&self, from: [f32; 3], to: [f32; 3], target: &str) -> Result<bool> {
        let hit = self.physics.ray(from, to)?;
        Ok(hit.is_none_or(|id| {
            id == target || self.owners.get(&id).is_some_and(|owner| owner == target)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, path::Path};

    fn load(name: &str) -> Result<(Level, [f32; 3])> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
        let project = ronin_project::load(&root)?;
        let scene = ronin_scene::load(&root, name)?;
        let feet = scene.world.transform(&"player".into())?.translation;
        Ok((Level::new(&scene.world, &project.assets)?, feet))
    }

    #[test]
    fn same_walk_crosses_only_the_open_wide_gate() -> Result<()> {
        for (scene, open, width, passes) in [
            ("courtyard", true, 0.9, true),
            ("narrow_gate", true, 0.65, false),
            ("courtyard", false, 0.9, false),
        ] {
            let (mut level, mut feet) = load(scene)?;
            assert!((level.width() - width).abs() < 1e-5);
            let mut contacts = BTreeSet::new();
            for tick in 1..=120 {
                let phase = if open {
                    (tick as f32 / 60.).min(1.)
                } else {
                    0.
                };
                let motion = level.move_player(feet, [0., 0., -0.05], phase, 0.)?;
                feet = motion.feet;
                contacts.extend(motion.contacts);
            }
            assert_eq!(level.physics.ticks(), 120);
            assert!(feet[1].abs() < 0.01, "{feet:?}");
            assert_eq!(
                contacts.iter().any(|c| c.starts_with("gate_frame/")),
                !passes,
                "scene {scene} open {open} at {feet:?} {contacts:?}"
            );
            assert!(
                if passes {
                    (feet[2] + 2.).abs() < 0.005
                } else if open {
                    (feet[2] - 0.457).abs() < 0.003
                        && contacts.contains("gate_frame/pillar_left")
                        && contacts.contains("gate_frame/pillar_right")
                } else {
                    (feet[2] - 0.37).abs() < 0.003
                },
                "scene {scene} open {open} at {feet:?} {contacts:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn first_hit_tracks_gate_and_lid_as_they_open() -> Result<()> {
        let (mut level, feet) = load("locked_gate")?;
        let (front, behind) = ([0., 1., 1.], [0., 1., -1.]);
        let (above_chest, beyond_chest) = ([0., 0.9, -5.], [0., 0.9, -7.]);
        assert!(level.visible(front, behind, "gate_frame")?);
        assert!(!level.visible(front, behind, "other")?);
        assert!(level.visible(above_chest, beyond_chest, "other")?);
        level.move_player(feet, [0.; 3], 1., 1.)?;
        assert!(level.visible(front, behind, "other")?);
        assert!(!level.visible(above_chest, beyond_chest, "other")?);
        assert!(level.visible(above_chest, beyond_chest, "reward_chest")?);
        assert!(level.move_player(feet, [0.; 3], 0., f32::NAN).is_err());
        assert_eq!(level.physics.ticks(), 1);
        assert!(level.visible(front, behind, "other")?);
        Ok(())
    }

    #[test]
    fn perimeter_and_walls_block_a_lateral_detour() -> Result<()> {
        let (mut level, feet) = load("courtyard")?;
        let lateral = level.move_player(feet, [8., 0., 0.], 1., 0.)?;
        assert!(lateral.contacts.contains(&"boundary/east".to_owned()));
        assert!(lateral.feet[0] < 6.);
        let forward = level.move_player(lateral.feet, [0., 0., -8.], 1., 0.)?;
        assert!(
            forward
                .contacts
                .iter()
                .any(|name| name.starts_with("wall_right/"))
        );
        assert!(forward.feet[2] > 0.);
        Ok(())
    }

    #[test]
    fn reflected_parent_scales_jamb_gap_and_places_the_rotating_leaf() -> Result<()> {
        use ronin_world::{Command, Spawn, Transform};
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
        let project = ronin_project::load(&root)?;
        let mut world = ronin_scene::load(&root, "courtyard")?.world;
        let transform = Transform {
            translation: [2., 0., -3.],
            rotation_xyzw: Quat::from_rotation_y(0.7).to_array(),
            scale: [-1.5, 1.5, 1.5],
        };
        world.queue(Command::Spawn(Spawn {
            id: "parent".into(),
            parent: None,
            transform,
            components: BTreeMap::new(),
        }));
        world.queue(Command::Reparent(
            "gate_frame".into(),
            Some("parent".into()),
        ));
        world.flush()?;
        let mut level = Level::new(&world, &project.assets)?;
        assert!((level.width() - 1.35).abs() < 1e-5);
        level.move_player([0., 0., 4.], [0.; 3], 1., 0.)?;
        // The clip rotates both the panel and its attached plate around
        // the left hinge. The independent positions use the recipe pivots.
        for (name, local) in [
            ("gate_frame/gate", Vec3::new(-0.482, 1.15, -0.45)),
            ("gate_frame/plate", Vec3::new(-0.453, 1., -0.775)),
        ] {
            let expected = transform.matrix()?.transform_point3(local);
            let center = level.physics.body_pose(name)?.center;
            assert!(
                expected.abs_diff_eq(center.into(), 1e-5),
                "{name} {expected:?} {center:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn box_preserves_mirrored_offset_and_rejects_shear() -> Result<()> {
        let mirror = Mat4::from_scale(Vec3::new(-2., 1., 3.));
        let mirrored = Obb::place(mirror, Vec3::X, Vec3::splat(0.5))?;
        assert_eq!(mirrored.center, -2. * Vec3::X);
        assert_eq!(mirrored.half, Vec3::new(1., 0.5, 1.5));
        assert!(Obb::place(mirror * Mat4::from_rotation_y(0.4), Vec3::ZERO, Vec3::ONE).is_err());
        Ok(())
    }
}
