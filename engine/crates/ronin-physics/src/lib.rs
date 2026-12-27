//! Headless fixed-step physics in metres. Scene poses own fixed bodies, an
//! animator publishes kinematic targets before step(), and Rapier owns dynamic
//! poses after step(). The character uses one independent vertical velocity.
use anyhow::{Context, Result, ensure};
use rapier3d::{
    control::{CharacterAutostep, CharacterLength, KinematicCharacterController},
    parry::query::ShapeCastOptions,
    prelude::*,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const DT: f32 = 1. / 60.;
pub const HEIGHT: f32 = 1.80;
pub const RADIUS: f32 = 0.35;
pub const MARGIN: f32 = 0.02;
pub const STEP_HEIGHT: f32 = 0.25;
pub const MAX_SLOPE_DEG: f32 = 45.;
const GRAVITY: f32 = 9.81;
// Rapier applies its offset in all directions. Inset the segment endpoints
// vertically so that the clearance envelope is exactly 1.80 m x 0.74 m.
const HALF_SEGMENT: f32 = HEIGHT * 0.5 - RADIUS - MARGIN;
const EPS: f32 = 0.0005;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    #[default]
    Fixed,
    Kinematic,
    Dynamic,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Layers {
    pub membership: u32,
    pub mask: u32,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            membership: u32::MAX,
            mask: u32::MAX,
        }
    }
}
impl Layers {
    fn groups(self) -> InteractionGroups {
        InteractionGroups::new(
            Group::from_bits_truncate(self.membership),
            Group::from_bits_truncate(self.mask),
            InteractionTestMode::And,
        )
    }
    fn solids(self) -> QueryFilter<'static> {
        QueryFilter::default()
            .groups(self.groups())
            .exclude_sensors()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BoxBody {
    pub kind: BodyKind,
    pub center: [f32; 3],
    pub rotation: [f32; 4],
    pub half: [f32; 3],
    pub layers: Layers,
    pub sensor: bool,
    pub mass_kg: f32,
}

impl Default for BoxBody {
    fn default() -> Self {
        Self {
            kind: BodyKind::Fixed,
            center: [0.; 3],
            half: [0.5; 3],
            rotation: [0., 0., 0., 1.],
            sensor: false,
            layers: Layers::default(),
            mass_kg: 1.,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct BodyPose {
    pub center: [f32; 3],
    pub rotation: [f32; 4],
    pub velocity: [f32; 3],
}

#[derive(Debug, Clone, Serialize)]
pub struct Motion {
    pub feet: [f32; 3],
    pub grounded: bool,
    pub contacts: Vec<String>,
    pub sensors: Vec<String>,
    pub vertical_velocity: f32,
    pub sliding: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub id: String,
    pub distance: f32,
    pub normal: [f32; 3],
}

pub struct Physics {
    world: PhysicsWorld,
    // The solver's incremental BVH has history-dependent traversal order.
    // Rebuild the character query tree in stable collider allocation order,
    // so simultaneous contacts resolve in the same order after loading.
    character_index: Option<BroadPhaseBvh>,
    poses_pending: bool,
    dynamic_count: usize,
    ids: BTreeMap<String, (RigidBodyHandle, ColliderHandle)>,
    names: BTreeMap<(u32, u32), String>,
    controller: KinematicCharacterController,
    vertical_velocity: f32,
    ticks: u64,
}

impl Default for Physics {
    fn default() -> Self {
        let mut world = PhysicsWorld::default();
        world.integration_parameters.dt = DT;
        world.integration_parameters.max_ccd_substeps = 4;
        world.gravity = Vector::NEG_Y * GRAVITY;
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(MARGIN),
            max_slope_climb_angle: MAX_SLOPE_DEG.to_radians(),
            min_slope_slide_angle: MAX_SLOPE_DEG.to_radians(),
            snap_to_ground: Some(CharacterLength::Absolute(0.12)),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(STEP_HEIGHT),
                min_width: CharacterLength::Absolute(0.18),
                include_dynamic_bodies: false,
            }),
            ..Default::default()
        };
        Self {
            world,
            character_index: None,
            poses_pending: false,
            dynamic_count: 0,
            ids: BTreeMap::new(),
            names: BTreeMap::new(),
            controller,
            vertical_velocity: 0.,
            ticks: 0,
        }
    }
}

fn vector(coords: [f32; 3]) -> Result<Vector> {
    ensure!(
        coords.iter().all(|v| v.is_finite() && v.abs() <= 1e6),
        "E_PHYSICS: unsupported vector"
    );
    Ok(Vector::from_array(coords))
}

fn pose(center: [f32; 3], rotation: [f32; 4]) -> Result<Pose> {
    let q = Rotation::from_array(rotation);
    ensure!(
        (q.length_squared() - 1.).abs() < 1e-4,
        "E_PHYSICS: expected unit xyzw quaternion"
    );
    Ok(Pose::from_parts(vector(center)?, q.normalize()))
}

fn character(feet: [f32; 3]) -> Result<Pose> {
    Ok(Pose::from_translation(
        vector(feet)? + Vector::Y * (HEIGHT * 0.5),
    ))
}

impl Physics {
    pub fn restore_vertical_velocity(&mut self, v: f32) -> Result<()> {
        ensure!(v.is_finite(), "E_PHYSICS_STATE: velocity is not finite");
        self.vertical_velocity = v;
        Ok(())
    }
    /// Continuous sphere sweep in metres. Only solid colliders obstruct a camera.
    pub fn camera_limit(&self, from: [f32; 3], to: [f32; 3], radius: f32) -> Result<f32> {
        ensure!(
            radius.is_finite() && radius > 0.,
            "E_CAMERA: invalid radius"
        );
        let start = vector(from)?;
        let direction = vector(to)? - start;
        let length = direction.length();
        let Some(axis) = direction.try_normalize() else {
            return Ok(0.);
        };
        let pose = Pose::from_translation(start);
        let hit = self.world.cast_shape(
            &pose,
            axis,
            &Ball::new(radius),
            ShapeCastOptions {
                max_time_of_impact: length,
                target_distance: 0.015,
                stop_at_penetration: true,
                ..Default::default()
            },
            Layers::default().solids(),
        );
        Ok(hit.map_or(length, |(_, h)| h.time_of_impact))
    }

    fn name(&self, h: ColliderHandle) -> &str {
        &self.names[&h.into_raw_parts()]
    }
    fn body(&self, id: &str) -> Result<RigidBodyHandle> {
        self.ids
            .get(id)
            .map(|p| p.0)
            .with_context(|| format!("E_BODY: missing {id}"))
    }
    pub fn ticks(&self) -> u64 {
        self.ticks
    }
    pub fn add_box(
        &mut self,
        id: &str,
        center: [f32; 3],
        half: [f32; 3],
        rotation: [f32; 4],
        moving: bool,
    ) -> Result<()> {
        self.insert_box(
            id,
            BoxBody {
                center,
                half,
                rotation,
                kind: if moving {
                    BodyKind::Kinematic
                } else {
                    BodyKind::Fixed
                },
                ..Default::default()
            },
        )
    }
    pub fn insert_box(&mut self, id: &str, spec: BoxBody) -> Result<()> {
        ensure!(
            !id.trim().is_empty() && !self.ids.contains_key(id),
            "E_ID: duplicate or empty body ID"
        );
        ensure!(
            spec.half.iter().all(|v| *v > 0. && *v <= 1e6)
                && spec.mass_kg > 0.
                && spec.mass_kg.is_finite(),
            "E_PHYSICS: invalid box dimensions or mass"
        );
        let body = match spec.kind {
            BodyKind::Fixed => RigidBodyBuilder::fixed(),
            BodyKind::Kinematic => RigidBodyBuilder::kinematic_position_based(),
            BodyKind::Dynamic => RigidBodyBuilder::dynamic().ccd_enabled(true),
        }
        .pose(pose(spec.center, spec.rotation)?);
        let [x, y, z] = spec.half;
        let shape = ColliderBuilder::cuboid(x, y, z)
            .sensor(spec.sensor)
            .active_collision_types(if spec.sensor {
                ActiveCollisionTypes::all()
            } else {
                ActiveCollisionTypes::default()
            })
            .collision_groups(spec.layers.groups())
            .mass(spec.mass_kg);
        if matches!(spec.kind, BodyKind::Dynamic) {
            self.dynamic_count += 1;
        }
        self.character_index = None;
        let pair = self.world.insert(body, shape);
        self.ids.insert(id.to_owned(), pair);
        self.names.insert(pair.1.into_raw_parts(), id.to_owned());
        // Populate the spatial index immediately while preserving insertion
        // flags for the solver's first island and contact update.
        self.world.broad_phase.set_aabb(
            &self.world.integration_parameters,
            pair.1,
            self.world.colliders[pair.1].compute_aabb(),
        );
        Ok(())
    }

    /// New target becomes authoritative on the next fixed tick.
    pub fn set_box(&mut self, id: &str, center: [f32; 3], rotation: [f32; 4]) -> Result<()> {
        let h = self.body(id)?;
        ensure!(
            self.world.bodies[h].is_kinematic(),
            "E_AUTHORITY: kinematic pose expected"
        );
        self.world.bodies[h].set_next_kinematic_position(pose(center, rotation)?);
        self.poses_pending = true;
        Ok(())
    }
    pub fn set_velocity(&mut self, id: &str, velocity: [f32; 3]) -> Result<()> {
        let h = self.body(id)?;
        ensure!(
            self.world.bodies[h].is_dynamic(),
            "E_AUTHORITY: dynamic body expected"
        );
        self.world.bodies[h].set_linvel(vector(velocity)?, true);
        Ok(())
    }
    pub fn body_pose(&self, id: &str) -> Result<BodyPose> {
        let body = &self.world.bodies[self.body(id)?];
        Ok(BodyPose {
            center: body.translation().to_array(),
            rotation: body.rotation().to_array(),
            velocity: body.linvel().to_array(),
        })
    }
    pub fn remove(&mut self, id: &str) -> Result<()> {
        let (body, shape) = self.ids.remove(id).context("E_BODY: unknown ID")?;
        if self.world.bodies[body].is_dynamic() {
            self.dynamic_count -= 1;
        }
        self.character_index = None;
        self.world.remove_body(body);
        self.names.remove(&shape.into_raw_parts());
        Ok(())
    }
    pub fn step(&mut self) -> Result<()> {
        let next = self
            .ticks
            .checked_add(1)
            .context("E_LIMIT: physics ticks")?;
        self.world.step();
        if self.dynamic_count > 0 || self.poses_pending {
            self.character_index = None;
            self.poses_pending = false;
        }
        ensure!(
            self.world.quarantine().is_empty(),
            "E_PHYSICS: non-finite solver state"
        );
        self.ticks = next;
        Ok(())
    }

    fn pair(&self, a: ColliderHandle, b: ColliderHandle) -> [String; 2] {
        let mut ids = [self.name(a).to_owned(), self.name(b).to_owned()];
        ids.sort();
        ids
    }
    pub fn contacts(&self) -> Vec<[String; 2]> {
        let mut out = self
            .world
            .contact_pairs()
            .filter(|p| {
                p.has_any_active_contact()
                    && self.world.colliders.contains(p.collider1)
                    && self.world.colliders.contains(p.collider2)
            })
            .map(|p| self.pair(p.collider1, p.collider2))
            .collect::<Vec<_>>();
        out.sort();
        out
    }
    pub fn overlaps(&self) -> Vec<[String; 2]> {
        let mut out = self
            .world
            .intersection_pairs()
            .filter(|p| p.4)
            .map(|(a, _, b, _, _)| self.pair(a, b))
            .collect::<Vec<_>>();
        out.sort();
        out
    }

    pub fn ray(&self, from: [f32; 3], to: [f32; 3]) -> Result<Option<String>> {
        Ok(self
            .ray_filtered(from, to, Layers::default())?
            .map(|h| h.id))
    }
    pub fn ray_filtered(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        layers: Layers,
    ) -> Result<Option<Hit>> {
        let start = vector(from)?;
        let delta = vector(to)? - start;
        let Some(dir) = delta.try_normalize() else {
            return Ok(None);
        };
        let hits =
            self.world
                .intersect_ray(Ray::new(start, dir), delta.length(), true, layers.solids());
        let nearest = hits.min_by(|(a, _, x), (b, _, y)| {
            x.time_of_impact
                .total_cmp(&y.time_of_impact)
                .then_with(|| self.name(*a).cmp(self.name(*b)))
        });
        Ok(nearest.map(|(h, _, hit)| Hit {
            id: self.name(h).to_owned(),
            distance: hit.time_of_impact,
            normal: hit.normal.to_array(),
        }))
    }
    /// Continuous cast. Hits are measured along the requested segment in metres.
    pub fn sweep_capsule(
        &self,
        feet: [f32; 3],
        delta: [f32; 3],
        layers: Layers,
    ) -> Result<Option<Hit>> {
        let start = character(feet)?;
        let v = vector(delta)?;
        let Some(direction) = v.try_normalize() else {
            return Ok(None);
        };
        let shape = Capsule::new_y(HALF_SEGMENT, RADIUS);
        let options = ShapeCastOptions {
            max_time_of_impact: v.length(),
            target_distance: MARGIN,
            stop_at_penetration: false,
            ..Default::default()
        };
        let hit = self
            .world
            .cast_shape(&start, direction, &shape, options, layers.solids());
        Ok(hit.map(|(h, hit)| Hit {
            id: self.name(h).to_owned(),
            distance: hit.time_of_impact,
            normal: hit.normal1.to_array(),
        }))
    }
    pub fn walk(&mut self, feet: [f32; 3], delta: [f32; 3]) -> Result<Motion> {
        self.walk_filtered(feet, delta, Layers::default())
    }

    /// Delta is measured in metres for this tick. The gameplay input mapper
    /// imposes the walking speed. Long moves still use continuous shape casts.
    pub fn walk_filtered(
        &mut self,
        feet: [f32; 3],
        delta: [f32; 3],
        layers: Layers,
    ) -> Result<Motion> {
        let position = character(feet)?;
        let mut requested = vector(delta)?;
        ensure!(
            requested.length() <= 100.,
            "E_LIMIT: displacement above 100 m per tick"
        );
        let speed = (self.vertical_velocity - GRAVITY * DT).max(-50.);
        requested.y += speed * DT;
        let shape = Capsule::new_y(HALF_SEGMENT, RADIUS);
        let index = self.character_index.get_or_insert_with(|| {
            let mut tree = BroadPhaseBvh::new();
            for id in self.names.values() {
                let h = self.ids[id].1;
                tree.set_aabb(
                    &self.world.integration_parameters,
                    h,
                    self.world.colliders[h].compute_aabb(),
                );
            }
            tree
        });
        let queries = index.as_query_pipeline(
            self.world.narrow_phase.query_dispatcher(),
            &self.world.bodies,
            &self.world.colliders,
            layers.solids(),
        );
        let mut contacts = BTreeSet::new();
        let result =
            self.controller
                .move_shape(DT, &queries, &shape, &position, requested, |hit| {
                    contacts.insert(self.names[&hit.handle.into_raw_parts()].clone());
                });
        let mut end = Pose::from_translation(position.translation + result.translation);
        // Re-anchor a grounded capsule on a horizontal support plane. The
        // iterative shape cast can leave it fractionally below the margin,
        // making the next tangential cast stop immediately.
        if result.grounded
            && let Some((_, floor)) = queries.cast_ray_and_get_normal(
                &Ray::new(end.translation, Vector::NEG_Y),
                HEIGHT * 0.5 + 0.006,
                true,
            )
            && floor.normal.y >= 1. - f32::EPSILON
            && floor.time_of_impact >= HEIGHT * 0.5 - 0.002
        {
            end.translation.y += HEIGHT * 0.5 - floor.time_of_impact;
        }

        let feet = end.translation - Vector::Y * (HEIGHT * 0.5);
        ensure!(feet.is_finite(), "E_PHYSICS: invalid character pose");
        // Keep stationary contacts even if the controller performed no cast.
        let envelope = Capsule::new_y(HALF_SEGMENT, RADIUS + MARGIN + EPS);
        for (id, _) in self.world.intersect_shape(end, &envelope, layers.solids()) {
            contacts.insert(self.name(id).to_owned());
        }
        let filter = QueryFilter::default()
            .groups(layers.groups())
            .exclude_solids();
        let mut sensors = self
            .world
            .intersect_shape(end, &shape, filter)
            .map(|(h, _)| self.name(h).to_owned())
            .collect::<Vec<_>>();
        sensors.sort();
        self.vertical_velocity = if result.grounded { 0. } else { speed };
        Ok(Motion {
            feet: feet.to_array(),
            grounded: result.grounded,
            contacts: contacts.into_iter().collect(),
            sensors,
            vertical_velocity: self.vertical_velocity,
            sliding: result.is_sliding_down_slope,
        })
    }
}
