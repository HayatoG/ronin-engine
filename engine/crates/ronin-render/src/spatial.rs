//! CPU observations from committed poses. The sample ratio describes sight
//! lines through physical solids. Only a rendered ID map measures pixel coverage.
use crate::{
    Camera,
    camera::{FAR, NEAR},
};
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Quat, Vec3};
use ronin_asset::collision::Shape;
use ronin_game::Game;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_OBJECTS: usize = 2048;
const MAX_SHAPES: usize = 8192;
const MAX_PAIRS: usize = 100_000;
const MAX_ROWS: usize = 24;
const EPS: f32 = 1e-4;

#[derive(Clone, Copy)]
struct Bounds {
    lo: Vec3,
    hi: Vec3,
}

impl Bounds {
    fn empty() -> Self {
        Self {
            lo: Vec3::splat(f32::INFINITY),
            hi: Vec3::splat(f32::NEG_INFINITY),
        }
    }
    fn center(self) -> Vec3 {
        (self.lo + self.hi) * 0.5
    }
    fn extent(self) -> Vec3 {
        (self.hi - self.lo) * 0.5
    }
    fn extend(&mut self, center: Vec3, half: Vec3) {
        self.lo = self.lo.min(center - half);
        self.hi = self.hi.max(center + half);
    }
    fn place(self, transform: Mat4) -> Self {
        let c = transform.transform_point3(self.center());
        let r = Mat3::from_mat4(transform).abs() * self.extent();
        Self {
            lo: c - r,
            hi: c + r,
        }
    }
}

struct Solid {
    owner: usize,
    part: String,
    center: Vec3,
    axes: Mat3,
    half: Vec3,
    extent: Vec3,
}

impl Solid {
    fn radius(&self, axis: Vec3) -> f32 {
        (self.axes.transpose() * axis).abs().dot(self.half)
    }
    /// Strict penetration of two oriented boxes. A shared face or edge is
    /// normal contact. Test all six face normals and nine cross products.
    fn penetrates(&self, other: &Self) -> bool {
        let delta = other.center - self.center;
        if delta
            .abs()
            .cmpge(self.extent + other.extent - Vec3::splat(EPS))
            .any()
        {
            return false;
        }
        let separates = |axis: Vec3| {
            axis.try_normalize()
                .is_some_and(|n| delta.dot(n).abs() >= self.radius(n) + other.radius(n) - EPS)
        };
        for i in 0..3 {
            let a = self.axes.col(i);
            if separates(a)
                || separates(other.axes.col(i))
                || (0..3).any(|j| separates(a.cross(other.axes.col(j))))
            {
                return false;
            }
        }
        true
    }
    fn closest(&self, point: Vec3) -> Vec3 {
        let local = self.axes.transpose() * (point - self.center);
        self.center + self.axes * local.clamp(-self.half * 0.99, self.half * 0.99)
    }
}

struct Ground {
    owner: Option<String>,
    inverse: Mat4,
    local: Bounds,
}

struct Scene {
    objects: Vec<(String, Bounds)>,
    solids: Vec<Solid>,
    ground: Option<Ground>,
}

fn collect(game: &Game) -> Result<Scene> {
    let world = game.world();
    let objects = world.query("Renderable")?;
    ensure!(
        objects.len() <= MAX_OBJECTS,
        "E_LIMIT: spatial object budget"
    );
    let mut scene = Scene {
        objects: vec![],
        solids: vec![],
        ground: None,
    };
    let mut work = 0;
    for id in objects {
        let index = scene.objects.len();
        let logical = world.component(&id, "Renderable")?["asset"]
            .as_str()
            .context("E_REFERENCE: asset")?;
        let asset = game
            .project
            .assets
            .get(logical)
            .context("E_REFERENCE: missing asset")?;
        let transform = world.global(&id)?;
        let physical = world
            .entity(&id)?
            .components
            .get("Collider")
            .is_some_and(|c| c["source"] == "asset")
            && id.0 != "player";
        let mut bounds = Bounds::empty();
        work += asset.bundle.nodes.len() + asset.bundle.colliders.len();
        ensure!(work <= 100_000, "E_LIMIT: spatial node budget");
        if physical && world.entity(&id)?.components.contains_key("Surface") {
            // Level merges the decorative tile joints into one support slab.
            let mut local = Bounds::empty();
            for c in &asset.cpu.colliders {
                local.lo = local.lo.min(c.rest_bounds.min.into());
                local.hi = local.hi.max(c.rest_bounds.max.into());
            }
            bounds = local.place(transform);
            scene.ground = Some(Ground {
                owner: Some(id.0.clone()),
                inverse: transform.inverse(),
                local,
            });
        } else if physical {
            for c in &asset.bundle.colliders {
                ensure!(
                    scene.solids.len() < MAX_SHAPES,
                    "E_LIMIT: spatial collider budget"
                );
                let part = format!("{id}/{}", asset.bundle.nodes[c.node].id);
                let pose = game.level.collider_pose(&part)?;
                let Shape::Box { half_extents, .. } = &c.shape else {
                    anyhow::bail!("E_COLLIDER: unsupported solid {part}");
                };
                // Level rejects shear and animated changes of collider size.
                let m = transform * Mat4::from_cols_array(&asset.cpu.rest_world[c.node]);
                let scale = Vec3::new(
                    m.x_axis.truncate().length(),
                    m.y_axis.truncate().length(),
                    m.z_axis.truncate().length(),
                );
                let half = Vec3::from_array(*half_extents) * scale;
                let center = Vec3::from_array(pose.center);
                let axes = Mat3::from_quat(Quat::from_array(pose.rotation));
                let extent = axes.abs() * half;
                bounds.extend(center, extent);
                scene.solids.push(Solid {
                    owner: index,
                    part,
                    center,
                    axes,
                    half,
                    extent,
                });
            }
        } else {
            // Use prepared draw bounds for scenery without physical shapes.
            for (i, node) in asset.bundle.nodes.iter().enumerate() {
                let Some(mesh) = node.mesh else { continue };
                let m = transform * Mat4::from_cols_array(&asset.cpu.rest_world[i]);
                let draws = &asset.cpu.buffer(mesh, 0)?.draws;
                work += draws.len();
                ensure!(work <= 100_000, "E_LIMIT: spatial draw budget");
                for draw in draws {
                    let placed = Bounds {
                        lo: draw.bounds.min.into(),
                        hi: draw.bounds.max.into(),
                    }
                    .place(m);
                    bounds.lo = bounds.lo.min(placed.lo);
                    bounds.hi = bounds.hi.max(placed.hi);
                }
            }
        }
        if !bounds.lo.is_finite() || !bounds.hi.is_finite() {
            ensure!(!physical, "E_BOUNDS: invalid collider bounds");
            continue;
        }
        scene.objects.push((id.0, bounds));
    }
    if scene.ground.is_none() && game.level.collider_pose("ground/default").is_ok() {
        scene.ground = Some(Ground {
            owner: None,
            inverse: Mat4::IDENTITY,
            local: Bounds {
                lo: Vec3::new(-25., -0.2, -25.),
                hi: Vec3::new(25., 0., 25.),
            },
        });
    }
    Ok(scene)
}

fn intersections(scene: &Scene) -> (Vec<Value>, usize, bool) {
    // Sweep along X. Dense piles still get a fixed pair budget.
    let mut ordered = scene.solids.iter().collect::<Vec<_>>();
    let start = |s: &Solid| s.center.x - s.extent.x;
    ordered.sort_by(|a, b| start(a).total_cmp(&start(b)));
    let mut pairs = BTreeSet::new();
    let mut rows = vec![];
    let mut checked = 0;
    for (i, a) in ordered.iter().enumerate() {
        for b in &ordered[i + 1..] {
            if start(b) >= a.center.x + a.extent.x {
                break;
            }
            if checked == MAX_PAIRS {
                return (rows, checked, true);
            }
            checked += 1;
            let pair = (a.owner.min(b.owner), a.owner.max(b.owner));
            if a.owner == b.owner || pairs.contains(&pair) || !a.penetrates(b) {
                continue;
            }
            if rows.len() == MAX_ROWS {
                return (rows, checked, true);
            }
            pairs.insert(pair);
            rows.push(
                json!({"a":scene.objects[a.owner].0,"b":scene.objects[b.owner].0,
                "parts":[a.part,b.part]}),
            );
        }
    }
    (rows, checked, false)
}

fn out_of_bounds(scene: &Scene) -> (Vec<Value>, bool) {
    let mut rows = vec![];
    if let Some(ground) = &scene.ground {
        let Bounds { lo, hi } = ground.local;
        for (name, bounds) in &scene.objects {
            if ground.owner.as_ref() == Some(name) {
                continue;
            }
            let p = ground.inverse.transform_point3(bounds.center());
            if p.x < lo.x - EPS
                || p.z < lo.z - EPS
                || p.x > hi.x + EPS
                || p.z > hi.z + EPS
                || p.y < lo.y - EPS
            {
                if rows.len() == MAX_ROWS {
                    return (rows, true);
                }
                rows.push(json!({"id":name,"center_in_ground":p.to_array()}));
            }
        }
    }
    (rows, false)
}

fn offscreen(hud: &Value, w: u32, h: u32) -> Result<(Vec<Value>, bool)> {
    let mut rows = vec![];
    let Some(children) = hud.get("children") else {
        return Ok((rows, false));
    };
    let nodes = children.as_array().context("E_HUD: children")?;
    ensure!(nodes.len() <= 2048, "E_LIMIT: spatial HUD budget");
    for node in nodes {
        let id = node["id"].as_str().context("E_HUD: id")?;
        let [x, y, width, height]: [f32; 4] =
            serde_json::from_value(node["rect"].clone()).context("E_HUD: rect")?;
        ensure!(
            [x, y, width, height].into_iter().all(f32::is_finite) && width >= 0. && height >= 0.,
            "E_HUD: invalid rect"
        );
        if x < -EPS || y < -EPS || x + width > w as f32 + EPS || y + height > h as f32 + EPS {
            if rows.len() == MAX_ROWS {
                return Ok((rows, true));
            }
            rows.push(json!({"id":id,"rect":node["rect"]}));
        }
    }
    Ok((rows, false))
}

/// First point on the closed segment inside the box, as a fraction of its length.
fn entry(origin: Vec3, delta: Vec3, bounds: Bounds) -> Option<f32> {
    let (mut near, mut far) = (0f32, 1f32);
    for i in 0..3 {
        if delta[i].abs() < f32::EPSILON {
            if origin[i] < bounds.lo[i] || origin[i] > bounds.hi[i] {
                return None;
            }
            continue;
        }
        let a = (bounds.lo[i] - origin[i]) / delta[i];
        let b = (bounds.hi[i] - origin[i]) / delta[i];
        near = near.max(a.min(b));
        far = far.min(a.max(b));
        if near > far {
            return None;
        }
    }
    Some(near)
}

fn first_object<'a>(
    scene: &'a Scene,
    game: &Game,
    origin: Vec3,
    end: Vec3,
) -> Result<Option<&'a str>> {
    let Some(hit) = game.level.cast_ray(origin.to_array(), end.to_array())? else {
        return Ok(None);
    };
    if let Some(owner) = scene.ground.as_ref().and_then(|g| g.owner.as_deref())
        && hit.id.strip_suffix("/surface") == Some(owner)
    {
        return Ok(Some(owner));
    }
    let owner = |s: &Solid| scene.objects[s.owner].0.as_str();
    if let Some(solid) = scene.solids.iter().find(|s| s.part == hit.id) {
        return Ok(Some(owner(solid)));
    }
    // The invisible perimeter stops the controller. An exterior camera can
    // still see through it. Recast against only the boxes of visible entities.
    let delta = end - origin;
    let mut first = None;
    if let Some(g) = &scene.ground
        && let Some(id) = g.owner.as_deref()
    {
        first = entry(
            g.inverse.transform_point3(origin),
            g.inverse.transform_vector3(delta),
            g.local,
        )
        .map(|f| (f, id));
    }
    for s in &scene.solids {
        let inverse = s.axes.transpose();
        if let Some(f) = entry(
            inverse * (origin - s.center),
            inverse * delta,
            Bounds {
                lo: -s.half,
                hi: s.half,
            },
        ) && first.is_none_or(|(best, _)| f < best)
        {
            first = Some((f, owner(s)));
        }
    }
    Ok(first.map(|(_, id)| id))
}

fn target_report(
    scene: &Scene,
    game: &Game,
    camera: Camera,
    w: u32,
    h: u32,
    target: Option<&str>,
    hints: &mut Vec<Value>,
) -> Result<Value> {
    let Some((index, (name, bounds))) = scene
        .objects
        .iter()
        .enumerate()
        .find(|(_, (id, _))| target == Some(id.as_str()))
    else {
        return Ok(json!({"id":target,"status":"unknown"}));
    };
    let center = bounds.center();
    let r = bounds.extent();
    let forward = (camera.target - camera.eye).normalize();
    let depth = forward.dot(center - camera.eye);
    let mut out = json!({"id":name,"status":"unknown","center_world":center.to_array(),
        "distance_m":camera.eye.distance(center),"depth_m":depth,
        "projected_center":camera.project(center,w,h),"far_m":FAR,
        "method":"collider_rays","samples":0,"visible_samples":0,"blockers":[]});
    let [x, y, z, q] = [0, 1, 2, 3].map(|i| camera.view_proj.row(i));
    let outside = [q + x, q - x, q + y, q - y, z]
        .into_iter()
        .any(|p| p.dot(center.extend(1.)) + p.truncate().abs().dot(r) < -EPS);
    if outside {
        out["status"] = json!("outside_frustum");
        return Ok(out);
    }
    if depth - forward.abs().dot(r) > FAR {
        out["status"] = json!("too_far");
        return Ok(out);
    }
    let mut rect = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for i in 0..8 {
        let mut corner = bounds.lo;
        for k in 0..3 {
            if i & (1 << k) != 0 {
                corner[k] = bounds.hi[k]
            }
        }
        if let Some([u, v, _]) = camera.project(corner, w, h) {
            rect = [
                rect[0].min(u),
                rect[1].min(v),
                rect[2].max(u),
                rect[3].max(v),
            ];
        }
    }
    if rect.iter().all(|v| v.is_finite()) {
        out["projected_bounds_xyxy"] = json!(rect);
        if rect[0] < 0. || rect[1] < 0. || rect[2] > w as f32 || rect[3] > h as f32 {
            hints.push(json!({"kind":"target_may_be_clipped","id":name}));
        }
        if (rect[2] - rect[0]).min(rect[3] - rect[1]) < 12. {
            hints.push(json!({"kind":"small_target","threshold_px":12,"id":name}));
        }
    }
    let solids = scene
        .solids
        .iter()
        .filter(|s| s.owner == index)
        .collect::<Vec<_>>();
    let mut probes = Vec::<Vec3>::new();
    for i in 0..27 {
        let offset = Vec3::from_array([i % 3, (i / 3) % 3, i / 9].map(|k| (k as f32 - 1.) * 0.82));
        let desired = center + offset * r;
        let point = solids
            .iter()
            .map(|s| s.closest(desired))
            .min_by(|a, b| {
                a.distance_squared(desired)
                    .total_cmp(&b.distance_squared(desired))
            })
            .unwrap_or(desired);
        if !probes.iter().any(|p| p.abs_diff_eq(point, EPS)) {
            probes.push(point)
        }
    }
    let mut blocked = BTreeMap::<String, usize>::new();
    let mut visible = 0;
    let mut samples = 0;
    for point in probes {
        let Some([u, v, d]) = camera.project(point, w, h) else {
            continue;
        };
        if !(0. ..w as f32).contains(&u)
            || !(0. ..h as f32).contains(&v)
            || !(0. ..=1.).contains(&d)
        {
            continue;
        }
        let offset = point - camera.eye;
        let z = forward.dot(offset);
        if z < NEAR {
            continue;
        }
        let origin = if camera.orthographic {
            point - forward * (z - NEAR)
        } else {
            camera.eye + offset * (NEAR / z)
        };
        samples += 1;
        if let Some(owner) = first_object(scene, game, origin, point)?
            && owner != name
        {
            *blocked.entry(owner.to_owned()).or_default() += 1;
            continue;
        }
        visible += 1;
    }
    out["samples"] = json!(samples);
    out["visible_samples"] = json!(visible);
    out["blockers"] = json!(
        blocked
            .into_iter()
            .map(|(id, n)| json!({"id":id,"rays":n}))
            .collect::<Vec<_>>()
    );
    if samples > 0 {
        out["status"] = json!(if visible > 0 { "visible" } else { "occluded" });
        out["visible_sample_ratio"] = json!(visible as f64 / samples as f64);
    }
    Ok(out)
}

/// Geometry reports physical box penetration, object centres relative to the
/// support slab and actual HUD rectangles. Aesthetic hints have their own list.
pub fn analyze(
    game: &Game,
    camera: Camera,
    w: u32,
    h: u32,
    hud: &Value,
    target: Option<&str>,
) -> Result<Value> {
    ensure!(w > 0 && h > 0, "E_RESOLUTION: empty viewport");
    ensure!(
        camera.eye.is_finite()
            && camera.target.is_finite()
            && camera.view_proj.is_finite()
            && (camera.target - camera.eye).try_normalize().is_some(),
        "E_CAMERA: invalid view"
    );
    let scene = collect(game)?;
    let mut heuristics = vec![];
    let target = target_report(&scene, game, camera, w, h, target, &mut heuristics)?;
    let (intersections, checks, a) = intersections(&scene);
    let (out_of_bounds, b) = out_of_bounds(&scene);
    let (hud_offscreen, c) = offscreen(hud, w, h)?;
    let mut passages = vec![];
    let mut bottlenecks = vec![];
    for (id, width) in game.level.passages() {
        let components = &game.world().entity(&id.into())?.components;
        let phase = if let Some(asset) = components
            .get("Renderable")
            .and_then(|v| v["asset"].as_str())
            .and_then(|k| game.project.assets.get(k))
        {
            game.state
                .clip_sample(id, components.get("Animator"), &asset.bundle, game.tick())?
                .map(|(_, phase)| phase)
        } else {
            None
        };
        let required = 2. * (0.35 + 0.02);
        let passage = json!({"id":id,"clear_width_m":width,"required_width_m":required,
            "spare_width_m":width-required,"open_fraction":phase});
        if width < required - EPS {
            bottlenecks.push(passage.clone())
        }
        passages.push(passage);
    }
    let report = json!({"schema_version":1,"tick":game.tick(),"scene":game.scene,"target":target,
        "geometry":{"objects":scene.objects.len(),"solid_boxes":scene.solids.len(),
            "intersection_method":"solid_obb_sat","pair_checks":checks,
            "intersections":intersections,"out_of_bounds":out_of_bounds,
            "bounds_method":"object_center_in_ground_frame",
            "ground_bounds":scene.ground.map(|g|json!({"min":g.local.lo.to_array(),"max":g.local.hi.to_array()})),
            "hud_offscreen":hud_offscreen,"passages":passages,"bottlenecks":bottlenecks,
            "truncated":a||b||c},"heuristics":heuristics});
    ensure!(
        serde_json::to_vec(&report)?.len() <= 48 * 1024,
        "E_LIMIT: spatial report"
    );
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ronin_game::{Simulation, level::Level};
    use ronin_world::Command;
    use std::path::Path;

    fn open(scene: &str) -> Result<Game> {
        Game::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard"),
            scene,
            48291,
        )
    }

    fn place(game: &mut Game, id: &str, p: [f32; 3]) -> Result<()> {
        let mut world = game.world().fork()?;
        let mut transform = world.transform(&id.into())?;
        transform.translation = p;
        world.queue(Command::SetTransform(id.into(), transform));
        world.flush()?;
        game.level = Level::new(&world, &game.project.assets)?;
        game.sim = Simulation::from_world(game.seed, world)?;
        Ok(())
    }

    fn chest(orthographic: bool) -> Result<Camera> {
        Camera::look(
            Vec3::new(0., 1.6, -1.5),
            Vec3::new(0., 0.58, -6.),
            16. / 9.,
            orthographic,
        )
    }

    fn inspect(game: &Game, camera: Camera) -> Result<Value> {
        Ok(analyze(game, camera, 640, 360, &Value::Null, Some("reward_chest"))?["target"].take())
    }

    #[test]
    fn moving_a_wall_occludes_the_chest_and_moving_it_back_restores_sight() -> Result<()> {
        let mut game = open("courtyard")?;
        for ortho in [false, true] {
            let camera = chest(ortho)?;
            let initial = inspect(&game, camera)?;
            assert_eq!(initial["status"], "visible", "{initial}");
            place(&mut game, "wall_left", [0., 0., -3.5])?;
            let blocked = inspect(&game, camera)?;
            assert_eq!(blocked["status"], "occluded", "{blocked}");
            assert_eq!(blocked["blockers"][0]["id"], "wall_left");
            assert_eq!(blocked["visible_samples"], 0);
            place(&mut game, "wall_left", [-3.32, 0., 0.])?;
            assert_eq!(inspect(&game, camera)?, initial);
        }
        Ok(())
    }

    #[test]
    fn invisible_controller_boundary_does_not_occlude_a_view_from_outside() -> Result<()> {
        let mut game = open("courtyard")?;
        let c = Camera::look(Vec3::new(0., 1.6, -19.), Vec3::new(0., 0.5, -6.), 1., false)?;
        let hit = game
            .level
            .cast_ray(c.eye.to_array(), c.target.to_array())?
            .unwrap();
        assert!(hit.id.starts_with("boundary/"));
        assert_eq!(inspect(&game, c)?["status"], "visible");
        place(&mut game, "wall_left", [0., 0., -7.])?;
        assert_eq!(inspect(&game, c)?["status"], "occluded");
        Ok(())
    }

    #[test]
    fn separate_distance_side_and_behind_from_occlusion() -> Result<()> {
        let game = open("courtyard")?;
        for ortho in [false, true] {
            let camera = chest(ortho)?;
            let behind = Camera::look(camera.eye, camera.eye + Vec3::Z, 1., ortho)?;
            assert_eq!(inspect(&game, behind)?["status"], "outside_frustum");
            let side = Camera::look(
                camera.eye + Vec3::X * 20.,
                camera.target + Vec3::X * 20.,
                1.,
                ortho,
            )?;
            assert_eq!(inspect(&game, side)?["status"], "outside_frustum");
            let far = Camera::look(camera.target + Vec3::Z * 120., camera.target, 1., ortho)?;
            assert_eq!(inspect(&game, far)?["status"], "too_far");
            let absent = analyze(&game, camera, 100, 100, &json!({}), Some("missing"))?;
            assert_eq!(absent["target"]["status"], "unknown");
        }
        Ok(())
    }

    #[test]
    fn intersections_offscreen_elements_and_gate_width_are_geometric_facts() -> Result<()> {
        let mut game = open("narrow_gate")?;
        place(&mut game, "wall_left", [0., 0., -6.])?;
        place(&mut game, "altar", [30., 0., -6.])?;
        let hud = json!({"children":[
            {"id":"in","rect":[0,0,640,360]},
            {"id":"left","rect":[-1,2,30,8]},
            {"id":"bottom","rect":[5,356,2,5]}
        ]});
        let report = analyze(&game, chest(false)?, 640, 360, &hud, None)?;
        let g = &report["geometry"];
        assert_eq!(g["truncated"], false);
        assert_eq!(g["hud_offscreen"].as_array().unwrap().len(), 2);
        assert_eq!(g["hud_offscreen"][0]["id"], "left");
        assert_eq!(g["bottlenecks"][0]["id"], "gate_frame");
        assert!(
            g["out_of_bounds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "altar")
        );
        assert!(
            g["intersections"].as_array().unwrap().iter().any(|p| {
                let pair = [&p["a"], &p["b"]];
                pair.iter().any(|s| *s == "wall_left") && pair.iter().any(|s| *s == "reward_chest")
            }),
            "{g}"
        );
        let wide = analyze(&open("courtyard")?, chest(false)?, 640, 360, &hud, None)?;
        assert_eq!(wide["geometry"]["bottlenecks"], json!([]));
        Ok(())
    }

    #[test]
    fn oriented_solids_can_share_aabb_space_without_penetration() {
        let axes = Mat3::from_rotation_y(0.8);
        let half = Vec3::new(2., 1., 0.1);
        let make = |s| Solid {
            owner: 0,
            part: String::new(),
            center: axes.z_axis * s,
            axes,
            half,
            extent: axes.abs() * half,
        };
        assert!(make(0.).penetrates(&make(0.19)));
        assert!(!make(0.).penetrates(&make(0.2)));
        assert!(!make(0.).penetrates(&make(1.)));
    }
}
