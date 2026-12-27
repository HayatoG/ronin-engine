use anyhow::{Context, Result, ensure};
use ronin_assets::AssetSource;
use ronin_forge_bridge::source::RecipeSource;
use ronin_game::Game;
use ronin_testkit::{Run, load};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub fn verify() -> Result<Value> {
    let root = Path::new("examples/courtyard");
    let wide = load(root, "complete_run")?;
    let narrow = load(root, "narrow_gate")?;
    let locked = load(root, "locked_gate")?;
    let frozen: Value = serde_json::from_slice(&fs::read("fixtures/winning-inputs.json")?)?;
    let input_hash = wide.input_hash()?;
    ensure!(
        input_hash == narrow.input_hash()?
            && wide.seed == narrow.seed
            && json!(wide.inputs) == frozen
            && json!(narrow.inputs) == frozen,
        "E_CHANGED_TEST: inputs changed"
    );
    for template in ["complete_run", "narrow_gate"] {
        let check: ronin_testkit::Scenario = serde_json::from_slice(&fs::read(format!(
            "crates/ronin-templates/templates/{template}.json"
        ))?)?;
        ensure!(
            check.seed == wide.seed && check.input_hash()? == input_hash,
            "E_CHANGED_TEST: template {template}"
        );
    }
    let denied = Run::play(root, &locked)?;
    ensure!(denied.report["ok"] == true, "E_LOCK: {}", denied.report);
    let complete = Run::play(root, &wide)?;
    ensure!(complete.report["ok"] == true, "E_WIDE: {}", complete.report);
    let project = ronin_project::load(root)?;
    let closed = Game::from_project(root, project.clone(), &narrow.fixture, narrow.seed)?;
    let blocked = Run::execute(closed, &narrow)?;
    ensure!(
        blocked.report["ok"] == true && blocked.report["measurements"]["passage_blocked"] == true,
        "E_NARROW: {}",
        blocked.report
    );
    let stop = &blocked.timeline[244];
    let touches = stop["contacts"].as_array().context("E_CONTACT")?;
    ensure!(
        stop["gate_ticks"] == 60
            && touches.contains(&json!("gate_frame/pillar_left"))
            && touches.contains(&json!("gate_frame/pillar_right")),
        "E_DIAGNOSTIC: {stop}"
    );
    let failed = wide.evaluate(&blocked.timeline)?;
    ensure!(failed["ok"] == false, "E_FALSE_POSITIVE");
    let mut corrected = project.clone();
    let before = &project.assets["narrow"];
    let recipe_path = root.join(&project.manifest["narrow"].source);
    let mut source = RecipeSource::open(&recipe_path)?;
    ensure!(source.revision() == before.revision.0, "E_SOURCE");
    source.set("clear_width_m", 0.90)?;
    let after = source.prepare("narrow".into())?;
    ensure!(
        before.bundle.meshes != after.bundle.meshes
            && before.bundle.colliders != after.bundle.colliders,
        "E_STALE_SHAPES"
    );
    let after_revision = after.revision.clone();
    corrected.assets.insert("narrow".into(), after);
    let mut replay = wide.clone();
    replay.fixture = narrow.fixture.clone();
    let patched = Game::from_project(root, corrected, &replay.fixture, replay.seed)?;
    let fixed = Run::execute(patched, &replay)?;
    ensure!(fixed.report["ok"] == true, "E_FIX: {}", fixed.report);
    let first = blocked
        .timeline
        .iter()
        .zip(&fixed.timeline)
        .position(|(a, b)| a["position"] != b["position"])
        .context("E_MISSING_DIFFERENCE")?;
    ensure!(first >= 125, "E_EARLY_DIFFERENCE: {}", first + 1);
    for (a, b) in complete.timeline.iter().zip(&fixed.timeline) {
        ensure!(
            a["position"] == b["position"]
                && a["events"] == b["events"]
                && a["inventory"] == b["inventory"],
            "E_MISMATCH: tick {}",
            a["tick"]
        );
    }
    let seal = |data: &[u8]| blake3::hash(data).to_hex().to_string();
    let hashes = json!({"rules":seal(include_bytes!("../../crates/ronin-game/src/rules.rs")),
        "game":seal(include_bytes!("../../crates/ronin-game/src/lib.rs")),
        "physics":seal(include_bytes!("../../crates/ronin-physics/src/lib.rs")),
        "entry":seal(&fs::read(root.join(&project.entry))?),"input_map":seal(&fs::read(root.join("input/actions.json"))?),
        "actions":input_hash,"expectations":seal(&serde_json::to_vec(&wide.assertions)?)});
    Ok(
        json!({"ok":true,"hashes":hashes,"seed":wide.seed,"ticks":wide.max_ticks,
        "narrow_as_complete_run":{"ok":false,"code":"E_PASSAGE_BLOCKED","assertions":failed["assertions"]},
        "locked_gate":denied.report,"complete_run":complete.report,"narrow_gate":blocked.report,
        "correction":{"asset":"narrow","before":before.revision,"after":after_revision,
        "first_position_difference":{"tick":first+1,"before":blocked.timeline[first]["position"],"after":fixed.timeline[first]["position"]},
        "result":fixed.report}}),
    )
}
