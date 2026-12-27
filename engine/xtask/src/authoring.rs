use anyhow::{Context, Result, ensure};
use ronin_authoring::{Batch, Mode, execute, execute_with, inspect, revision};
use ronin_game::Game;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn batch(root: &Path, request: &str, operations: Value) -> Result<Batch> {
    let project = ronin_project::load(root)?;
    Ok(serde_json::from_value(
        json!({"schema_version":1,"project_id":project.id,
        "request_id":request,"expected_revision":revision(root)?,"operations":operations}),
    )?)
}
fn instance(id: &str, x: f32) -> Value {
    json!({"op":"entity.create","scene":"courtyard","entity":{
        "id":id,"prefab":"pedestal","components":{"Transform":{"translation":[x,0,5.5]}}
    }})
}
fn model(root: &Path) -> Result<Value> {
    let build = batch(
        root,
        "new-prop",
        json!([
            {"op":"forge.create","asset_id":"marker","recipe":{
                "schema_version":1,"parameters":{"width":0.32},"materials":{"lacquer":[0.49,0.018,0.01,1]},
                "nodes":{"base":{"kind":"box","size":[{"parameter":"width"},0.9,0.35],"pivot":[0,0.45,0],"material":"lacquer"}}}},
            {"op":"prefab.create","prefab":{"schema_version":1,"prefab_id":"pedestal",
                "components":{"Renderable":{"asset":"marker"},"Collider":{"source":"asset"}}}},
            instance("east",3.),instance("west",-3.)
        ]),
    )?;
    let added = execute(root, Mode::Apply, &build, None)?;
    let prior = inspect(root, "marker")?["asset_revision"].clone();
    let local = batch(
        root,
        "local",
        json!([
            {"op":"asset.fork","asset_id":"marker","expected_asset_revision":prior,"new_id":"east_marker"},
            {"op":"asset.bind","asset_id":"east_marker","scene":"courtyard","entity_id":"east"}
        ]),
    )?;
    execute(root, Mode::Apply, &local, None)?;
    let copy = inspect(root, "east_marker")?["asset_revision"].clone();
    let edit = batch(
        root,
        "wider",
        json!([
            {"op":"forge.set_parameter","asset_id":"east_marker","expected_asset_revision":copy,"parameter":"width","value":0.66},
            {"op":"asset.rebuild_and_bind","asset_id":"east_marker","scope":"all_instances"}
        ]),
    )?;
    let widened = execute(root, Mode::Apply, &edit, None)?;
    let project = ronin_project::load(root)?;
    let loaded = ronin_scene::load(root, "courtyard")?;
    let map = ronin_scene::bindings::map(&loaded, &project.assets)?;
    let width = |id: &str| -> Result<f64> {
        let b = &map[id]["bounds"];
        Ok(b["max"][0].as_f64().context("upper bound")?
            - b["min"][0].as_f64().context("lower bound")?)
    };
    let (east, west) = (width("east")?, width("west")?);
    ensure!(
        (east - 0.66).abs() < 1e-5
            && (west - 0.32).abs() < 1e-5
            && map["east"]["collider_count"] == 1
            && map["west"]["collider_count"] == 1
            && inspect(root, "marker")?["asset_revision"] == prior,
        "E_LOCAL_EDIT"
    );
    Ok(
        json!({"created":added["revision"],"changed":widened["revision"],"east":east,"west":west,
        "assets":["marker","east_marker"],"colliders":2}),
    )
}

pub fn verify() -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let root = &tmp.path().join("stage");
    crate::desktop::copy_dir(Path::new("examples/courtyard"), root)?;
    let narrow = ronin_testkit::load(root, "narrow_gate")?;
    let wide = ronin_testkit::load(root, "complete_run")?;
    let frames = wide.frames()?;
    ensure!(frames == narrow.frames()?, "E_CHANGED_TEST");
    let blocked = ronin_testkit::Run::play(root, &narrow)?;
    ensure!(
        blocked.report["ok"] == true && blocked.report["measurements"]["passage_blocked"] == true,
        "E_BASELINE"
    );
    let mut live = Game::open(root, &narrow.fixture, narrow.seed)?;
    live.bind_part("gate_frame".into(), "pillar_left".into())?;
    for input in &frames[..130] {
        live.step(input)?;
    }
    let snapshot = live.snapshot();
    ensure!(
        live.state.flags.gate_open
            && !live
                .world()
                .entity(&"key".into())?
                .components
                .contains_key("Renderable"),
        "E_BEFORE"
    );
    let old = live.project.assets["narrow"].bundle.clone();
    let old_rev = inspect(root, "narrow")?;
    let fix = json!({"op":"forge.set_parameter","asset_id":"narrow",
        "expected_asset_revision":old_rev["asset_revision"],"parameter":"clear_width_m","value":0.90});
    let bad = json!({"op":"component.set","scene":"narrow_gate","entity_id":"missing","component":"Tag","value":{"value":"wrong"}});
    let failed = batch(root, "invalid", json!([fix, bad]))?;
    let error = execute(root, Mode::Apply, &failed, Some(&mut live)).unwrap_err();
    let original = revision(root)?;
    ensure!(
        format!("{error:#}").contains("operations[1]")
            && live.snapshot() == snapshot
            && original == failed.expected_revision
            && inspect(root, "narrow")? == old_rev,
        "E_ROLLBACK: {error:#}"
    );
    let bind = json!({"op":"asset.rebuild_and_bind","asset_id":"narrow","scope":"all_instances"});
    let correct = batch(root, "door-fix-01", json!([fix, bind]))?;
    let preview = execute(root, Mode::Plan, &correct, Some(&mut live))?;
    ensure!(
        preview["revision"] == original
            && revision(root)? == original
            && live.snapshot() == snapshot,
        "E_PLAN"
    );
    let upload = execute_with(root, Mode::Apply, &correct, Some(&mut live), |candidate| {
        ensure!((candidate.level.width() - 0.90).abs() < 1e-5, "E_WIDTH");
        anyhow::bail!("E_GPU_TEST: interrupted upload")
    })
    .unwrap_err();
    ensure!(
        upload.to_string().contains("E_GPU_TEST")
            && revision(root)? == original
            && live.snapshot() == snapshot,
        "E_STAGE: {upload}"
    );
    let applied = execute(root, Mode::Apply, &correct, Some(&mut live))?;
    ensure!(
        applied["revision"] == revision(root)?
            && preview["proposed_revision"] == applied["revision"]
            && preview["changed"] == applied["changed"]
            && live.tick() == 130
            && live.state.flags.gate_open
            && !live
                .world()
                .entity(&"key".into())?
                .components
                .contains_key("Renderable")
            && old.revision != live.project.assets["narrow"].bundle.revision,
        "E_BIND"
    );
    ensure!(
        execute(root, Mode::Apply, &correct, Some(&mut live))? == applied,
        "E_IDEMPOTENCY"
    );
    let mut retry = correct.clone();
    retry.request_id = "old-revision".into();
    ensure!(
        execute(root, Mode::Apply, &retry, None)
            .unwrap_err()
            .to_string()
            .contains("E_REVISION_CONFLICT"),
        "E_STALE"
    );
    for input in &frames[130..] {
        live.step(input)?;
    }
    ensure!(
        live.state.flags.victory,
        "E_LIVE: gate or progress not updated"
    );
    let full = Game::open(root, &narrow.fixture, wide.seed)?;
    let mut expected = wide.clone();
    expected.fixture = narrow.fixture.clone();
    let replay = ronin_testkit::Run::execute(full, &expected)?;
    ensure!(replay.report["ok"] == true, "E_PASSAGE: {}", replay.report);
    let undo = execute(root, Mode::Undo, &batch(root, "reverse", json!([]))?, None)?;
    let width = |root: &Path| -> Result<f32> {
        Ok(Game::open(root, &narrow.fixture, wide.seed)?.level.width())
    };
    ensure!(
        undo["revision"] != original && (width(root)? - 0.65).abs() < 1e-5,
        "E_UNDO"
    );
    let redo = execute(root, Mode::Redo, &batch(root, "forward", json!([]))?, None)?;
    ensure!(
        redo["revision"] != applied["revision"] && (width(root)? - 0.90).abs() < 1e-5,
        "E_REDO"
    );
    let local = model(root)?;
    let asset = fs::read(root.join("assets/source/narrow.forge.json"))?;
    Ok(
        json!({"ok":true,"applied":applied,"rollback":format!("{error:#}"),"upload_rejected":true,
        "before":blocked.report["measurements"],"after":replay.report["measurements"],
        "active":live.snapshot(),"undo":undo["revision"],"redo":redo["revision"],"local":local,
        "source":blake3::hash(&asset).to_hex().to_string()}),
    )
}
