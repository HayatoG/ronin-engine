//! Exercise the real ECS, collision world and GPU at an activation boundary.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use ronin_assets::{AssetSource, runtime::RuntimeSource};
use ronin_core::InputFrame;
use ronin_forge_bridge::{pair, source::chest};
use ronin_game::{Game, live::LiveSwap};
use ronin_render::{Camera, Extractor, Frame, Renderer};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc, time::Instant};

const ASSET: &str = "chest_oak";
const ENTITIES: [(&str, f32); 2] = [("reward_chest", -1.05), ("closed_copy", 1.05)];
const WIDTH: u32 = 640;
const HEIGHT: u32 = 320;

fn fixture() -> Result<Game> {
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/courtyard");
    let project = ronin_project::load_runtime(&original)?;
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("scenes"))?;
    let entities = ENTITIES.map(|(id, x)| {
        json!({"id":id,"components":{
            "Transform":{"translation":[x,0.,0.]},
            "Renderable":{"asset":ASSET},"Collider":{"source":"asset"},
            "Animator":{"clip":"open","autoplay":false},
            "Tag":{"value":if x<0. {"looted"} else {"available"}}
        }})
    });
    fs::write(
        dir.path().join("scenes/exhibit.scene.json"),
        serde_json::to_vec(&json!({"schema_version":1,"scene_id":"exhibit","entities":entities}))?,
    )?;
    let mut game = Game::from_project(dir.path(), project, "exhibit", 48291)?;
    for (id, _) in ENTITIES {
        game.bind_part(id.into(), "hinge_left".into())?;
    }
    // This diagnostic scene has no controller. Its two distinct poses remain
    // stationary across the fixed tick. The game itself owns the opening phase.
    game.state.lid_ticks = 36;
    game.state.flags.chest_open = true;
    game.state.inventory.seal = 1;
    game.level.restore_pose(&game.state)?;
    for _ in 0..119 {
        game.step(&InputFrame::default())?;
    }
    Ok(game)
}

fn stage(game: &Game, source: &impl AssetSource) -> Result<LiveSwap> {
    let candidate = source.prepare(ASSET.into())?;
    game.stage_asset(candidate, &game.project.assets[ASSET].revision)
}

fn frame(extractor: &mut Extractor, game: &Game) -> Result<Frame> {
    let camera = Camera::look(
        Vec3::new(0., 1.25, 3.4),
        Vec3::new(0., 0.55, 0.),
        WIDTH as f32 / HEIGHT as f32,
        false,
    )?;
    extractor.extract(game, camera)
}

fn object(frame: &Frame, entity: &str) -> Result<u32> {
    frame
        .ids
        .iter()
        .find_map(|(&key, name)| (name == entity).then_some(key))
        .with_context(|| format!("E_RENDER_ID: {entity}"))
}

/// Compare the actual Rapier body and extracted draw transform against an
/// independent sample from the Forge clip. Measure the base by casting rays
/// from outside each instance, avoiding the lid, feet and hinge.
fn inspect(game: &Game, frame: &Frame, expected_width: f32) -> Result<Value> {
    let asset = &game.project.assets[ASSET];
    let bundle = &asset.bundle;
    let lid = asset.bindings["lid"];
    let clip = bundle
        .clips
        .iter()
        .position(|clip| clip.id == "open")
        .context("E_CLIP")?;
    let mut rows = Vec::new();
    for ((id, x), phase) in ENTITIES.into_iter().zip([0.6, 0.]) {
        let origin = game.position(id)?;
        ensure!(origin == [x, 0., 0.], "E_TRANSFORM: {id}");
        let hit = game
            .level
            .cast_ray([x + x.signum(), 0.03, 0.], [x, 0.03, 0.])?
            .context("E_COLLIDER: missed base")?;
        let width = (1. - hit.distance) * 2.;
        ensure!(
            hit.id == format!("{id}/base") && (width - expected_width).abs() < 1e-5,
            "E_COLLIDER: {id} hit {hit:?}, width {width}"
        );
        let nodes = bundle.sample(clip, bundle.clips[clip].duration() * phase)?;
        let pose = bundle.world_matrices(&nodes)?;
        let model = game.world().global(&id.into())? * Mat4::from_cols_array(&pose[lid]);
        let key = object(frame, id)?;
        ensure!(
            frame
                .batches
                .iter()
                .flat_map(|b| &b.instances)
                .any(|instance| instance.id == key && instance.model.abs_diff_eq(model, 1e-5)),
            "E_POSE: {id} draw missing or unposed"
        );
        let shape = &bundle
            .colliders
            .iter()
            .find(|c| c.node == lid)
            .context("E_COLLIDER: lid")?
            .shape;
        let ronin_asset::collision::Shape::Box { center, .. } = shape else {
            anyhow::bail!("E_COLLIDER: expected a box on lid")
        };
        let actual = game.level.collider_pose(&format!("{id}/lid"))?;
        let expected_center = model.transform_point3(Vec3::from_array(*center));
        let rotation = Quat::from_array(actual.rotation);
        ensure!(
            expected_center.abs_diff_eq(Vec3::from_array(actual.center), 1e-5)
                && (rotation * Vec3::Y).abs_diff_eq(model.y_axis.truncate(), 1e-5),
            "E_POSE: animated collider mismatch on {id}"
        );
        rows.push(
            json!({"entity":id,"position":origin,"phase":phase,"width_m":width,
            "lid_center":actual.center,"rotation":actual.rotation,"id":key}),
        );
    }
    Ok(json!(rows))
}

fn draw(gpu: &mut Renderer, frame: &Frame) -> Result<Value> {
    gpu.draw(frame, WIDTH, HEIGHT)?;
    let image = gpu.capture(frame)?.finish(&gpu.device)?;
    let mut widths = Vec::new();
    for (entity, _) in ENTITIES {
        let object_id = object(frame, entity)?;
        let mut lo = WIDTH;
        let mut hi = 0;
        for (i, &id) in image.ids.iter().enumerate() {
            if object_id == id {
                let x = i as u32 % WIDTH;
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        ensure!(
            hi > lo && lo > 0 && hi < WIDTH - 1,
            "E_RENDER_ID: {entity} not visible"
        );
        widths.push(hi - lo + 1);
    }
    Ok(
        json!({"color":blake3::hash(image.color.as_raw()).to_hex().as_str(),
        "widths_px":widths, "metrics":gpu.metrics()}),
    )
}

fn negatives(game: &Game, mut source: ronin_forge_bridge::source::RecipeSource) -> Result<Value> {
    let before = game.snapshot();
    let asset = game.project.assets[ASSET].clone();
    source.remove("hinge_left")?;
    let missing = stage(game, &source)
        .err()
        .context("E_ACCEPTED_DANGLING")?
        .to_string();
    ensure!(
        missing.contains("E_PART_IN_USE")
            && missing.contains("hinge_left")
            && ENTITIES.iter().all(|(name, _)| missing.contains(name)),
        "E_DEPENDENTS: {missing}"
    );
    let (glb, _) = pair("chest")?;
    let (_, manifest) = pair("door")?;
    let mismatch = stage(
        game,
        &RuntimeSource {
            glb: &glb,
            manifest: &manifest,
        },
    )
    .err()
    .context("E_ACCEPTED_WRONG_MANIFEST")?
    .to_string();
    ensure!(mismatch.contains("E_INTEGRITY"), "E_MANIFEST: {mismatch}");
    let active = &game.project.assets[ASSET];
    ensure!(
        game.snapshot() == before
            && Arc::ptr_eq(&active.bundle, &asset.bundle)
            && Arc::ptr_eq(&active.cpu, &asset.cpu),
        "E_ROLLBACK"
    );
    Ok(json!({"missing_part":missing,"wrong_manifest":mismatch}))
}

pub fn verify() -> Result<Value> {
    let mut game = fixture()?;
    let mut extractor = Extractor::default();
    let mut gpu = Renderer::offscreen()?;
    let original = game.project.assets[ASSET].clone();
    let state = game.state.clone();
    let world = game.world().snapshot();
    let previous_frame = frame(&mut extractor, &game)?;
    let before = inspect(&game, &previous_frame, 1.2)?;
    let first = draw(&mut gpu, &previous_frame)?;
    let started = Instant::now();
    let (source, asset) = std::thread::spawn(|| -> Result<_> {
        let mut source = chest()?;
        source.set("width_m", 1.6)?;
        let asset = source.prepare(ASSET.into())?;
        Ok((source, asset))
    })
    .join()
    .map_err(|_| anyhow::anyhow!("E_PREPARE: worker"))??;
    let plan = game.stage_asset(asset, &original.revision)?;
    let preparation_us = started.elapsed().as_micros();
    ensure!(
        plan.diff().entities.len() == 2
            && game.tick() == 119
            && Arc::ptr_eq(&game.project.assets[ASSET].bundle, &original.bundle),
        "E_EARLY_ACTIVATION"
    );
    let (diff, (next, after)) = game.apply_asset(plan, &InputFrame::default(), |candidate| {
        let next = frame(&mut extractor, candidate)?;
        let after = inspect(candidate, &next, 1.6)?;
        let image = draw(&mut gpu, &next)?;
        Ok((image, after))
    })?;
    ensure!(
        game.tick() == 120
            && diff.tick == game.tick()
            && game.state == state
            && game.world().snapshot() == world
            && game.project.assets[ASSET].revision == diff.revision,
        "E_STATE: activation changed instances"
    );
    for i in 0..2 {
        ensure!(
            next["widths_px"][i].as_u64() > first["widths_px"][i].as_u64(),
            "E_GPU_SWAP: no visible growth for instance {i}"
        );
    }
    ensure!(
        first["color"] != next["color"]
            && first["metrics"]["buffer_allocations"].as_u64()
                < next["metrics"]["buffer_allocations"].as_u64(),
        "E_GPU_SWAP: unchanged buffers"
    );
    let errors = negatives(&game, source)?;
    let retained = draw(&mut gpu, &previous_frame)?;
    ensure!(
        retained["color"] == first["color"],
        "E_RETAIN: old draw resources"
    );
    let active = frame(&mut extractor, &game)?;
    ensure!(
        inspect(&game, &active, 1.6)? == after
            && draw(&mut gpu, &active)?["color"] == next["color"],
        "E_ROLLBACK: collision or rendering changed"
    );
    Ok(
        json!({"ok":true,"diff":diff,"preparation_us":preparation_us,"before":before,
        "after":after,"gpu_before":first,"gpu_after":next,"rollback":errors,
        "retained_frame":true,"state":state}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_swap_is_atomic_across_the_game_tick() -> Result<()> {
        let mut game = fixture()?;
        let mut source = chest()?;
        source.set("width_m", 1.6)?;
        let before = game.snapshot();
        let plan = stage(&game, &source)?;
        let stale = stage(&game, &source)?;
        let failed = game.apply_asset(plan, &InputFrame::default(), |_| -> Result<()> {
            anyhow::bail!("E_GPU_UPLOAD")
        });
        assert!(failed.unwrap_err().to_string().contains("E_GPU_UPLOAD"));
        assert_eq!(game.snapshot(), before);
        let mut extractor = Extractor::default();
        inspect(&game, &frame(&mut extractor, &game)?, 1.2)?;
        let plan = stage(&game, &source)?;
        let (diff, ()) = game.apply_asset(plan, &InputFrame::default(), |_| Ok(()))?;
        assert_eq!(diff.tick, 120);
        assert_eq!(diff.entities.len(), 2);
        inspect(&game, &frame(&mut extractor, &game)?, 1.6)?;
        let committed = game.snapshot();
        let retry = game.apply_asset(stale, &InputFrame::default(), |_| Ok(()));
        assert!(retry.unwrap_err().to_string().contains("E_STALE_PLAN"));
        negatives(&game, source)?;
        assert_eq!(game.snapshot(), committed);
        Ok(())
    }
}
