use anyhow::{Context, Result, ensure};

use ronin_game::Game;
use ronin_project::Program;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

// The old build has a different origin digest. Keep strict replay validation
// intact and drive the new game exclusively from the three recorded inputs.
fn compare(root: &Path) -> Result<Vec<Value>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.ronin/evidence/E18");
    let reference: Value = serde_json::from_slice(&fs::read(dir.join("reference.json"))?)?;
    let mut runs = Vec::new();
    for name in ["complete_run", "locked_gate", "narrow_gate"] {
        let expected = &reference["runs"][name];
        let scenario = ronin_testkit::load(root, name)?;
        let tape = ronin_replay::Replay::read(&dir.join(format!("{name}.replay.json")))?;
        let mut game = tape.start(root, true)?;
        ensure!(
            game.seed == 48291
                && game.scene == scenario.fixture
                && tape.scenes.is_empty()
                && ronin_core::digest(&tape.inputs)? == expected["input_hash"]
                && scenario.input_hash()? == expected["input_hash"],
            "E_INPUT: {name}"
        );
        let mut events = vec![];
        let mut timeline = vec![];
        let mut contact = Value::Null;
        let mut passages = vec![];
        for tick in 1..=tape.inputs.len() as u64 {
            tape.advance(root, &mut game, tick, true)?;
            let p = &game.state;
            if !p.events.is_empty() {
                events.push(json!({"tick":tick,"events":p.events,"position":p.position}));
            }
            for event in &p.event_records {
                if event.name == "passage" {
                    passages.push(json!([tick, event.source, event.target, event.direction]));
                }
            }
            if contact.is_null()
                && let Some(part) = p.contacts.iter().find(|id| id.starts_with("gate_frame/"))
            {
                contact = json!({"tick":tick,"part":part,"position":p.position});
            }
            timeline.push(game.snapshot());
        }
        ensure!(
            json!(events) == expected["events"],
            "E_EVENTS: {name} {events:?}"
        );
        ensure!(
            contact == expected["measurements"]["first_gate_contact"],
            "E_CONTACT: {name} {contact}"
        );
        let crossings = if name == "complete_run" {
            json!([[157, "player", "gate_frame", "forward"]])
        } else {
            json!([])
        };
        ensure!(json!(passages) == crossings, "E_PASSAGE: {name}");
        let last = timeline.last().context("E_EMPTY")?;
        for (key, value) in expected["final"].as_object().context("E_REFERENCE")? {
            if !matches!(key.as_str(), "revision" | "digest") {
                ensure!(
                    &last[key] == value,
                    "E_STATE: {name}.{key} {} vs {value}",
                    last[key]
                );
            }
        }
        let report = scenario.evaluate(&timeline)?;
        ensure!(
            report["ok"] == true && report["assertions"] == expected["assertions"],
            "E_SCENARIO: {name}"
        );
        let metrics = game.script_metrics();
        ensure!(metrics["calls"] == game.tick(), "E_DOUBLE_EXECUTION");
        runs.push(
            json!({"name":name,"ticks":game.tick(),"events":events,"passages":passages,
            "first_gate_contact":contact,"flags":last["flags"],"inventory":last["inventory"],
            "clips":last["clips"],"assertions":scenario.assertions.len(),"digest":last["digest"]}),
        );
    }
    Ok(runs)
}

#[test]
fn e18_input_tapes_match_events_collisions_and_final_state() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/courtyard");
    println!("{}", serde_json::to_string_pretty(&compare(&root)?)?);
    Ok(())
}

fn command(expression: &str) -> Program {
    Program::new(
        "unit".into(),
        "v1".into(),
        format!("var Ronin={{default:function(req){{ {expression} }} }};"),
        String::new(),
    )
}
fn reload(root: &Path) -> Result<Value> {
    let mut game = Game::open(root, "courtyard", 48291)?;
    let spec = ronin_testkit::load(root, "complete_run")?;
    let frames = spec.frames()?;
    for input in &frames[..23] {
        game.step(input)?;
    }
    let before = game.snapshot();
    let mut errors = Vec::new();
    for (source, code) in [
        ("while(true){}", "E_SCRIPT_TIMEOUT"),
        (
            "return {sdk_major:2,commands:Array(129).fill({op:'flag',key:'a',value:true})}",
            "E_SCRIPT_LIMIT",
        ),
        (
            "return {sdk_major:2,commands:[{op:'hide',entity:'key'}]}",
            "E_MIGRATION",
        ),
        (
            "return {sdk_major:2,commands:req.phase==='migrate'?[]:[{op:'flag',key:'chest_open',value:true},{op:'item',item:'seal',entity:'player',delta:-1}]}",
            "E_SCRIPT_INVENTORY",
        ),
    ] {
        let error = game
            .reload_script(command(source), &frames[23])
            .unwrap_err();
        ensure!(
            format!("{error:#}").contains(code) && game.snapshot() == before,
            "E_ROLLBACK: {code}: {error:#}"
        );
        errors.push(code);
    }
    game.step(&frames[23])?;
    ensure!(
        game.state.inventory.key == 1 && game.state.events == ["key_collected"],
        "E_PREVIOUS_VM"
    );
    let install=game.reload_script(command("return {sdk_major:2,commands:req.phase==='migrate'?[{op:'set',key:'bonus',value:7}]:[{op:'objective',text:'Bônus '+req.state.bonus}]}"),&frames[24])?;
    ensure!(
        game.state.objective.as_deref() == Some("Bônus 7") && game.tick() == 25,
        "E_MIGRATION: {install}"
    );
    // Fail on a later moving tick after a successful activation.
    let delayed = command(
        "return {sdk_major:2,commands:req.phase==='migrate'||req.tick===26?[]:[{op:'flag',key:'chest_open',value:true},{op:'item',entity:'player',item:'seal',delta:-1}]}",
    );
    game.reload_script(delayed, &frames[25])?;
    let active = game.snapshot();
    ensure!(
        game.step(&frames[26]).is_err() && game.snapshot() == active,
        "E_ROLLBACK: live tick"
    );
    Ok(json!({"activation":install,"rejections":errors,"live_tick_reverted":true}))
}

fn compile_cases(root: &Path) -> Result<Value> {
    let dir = tempfile::tempdir()?;
    let work = dir.path();
    fs::create_dir(work.join("src"))?;
    let file = work.join("src/main.ts");
    fs::write(&file, ronin_sdk::EXAMPLE)?;
    let compile = || ronin_compiler::compile(work, "src/main.ts", ronin_sdk::SDK);
    let example = compile()?;
    let mut vm = ronin_script::Vm::new(&example.js, &example.map)?;
    let collect = json!({"actor":"player","target":"reward_chest"});
    let req = json!({"sdk_major":2,"resources":[],"phase":"tick","tick":1,"seed":48291,"actor":"player",
        "actions":{"pressed":["interact"],"held":["interact"],"movement":[0,0],"look":[0,0]},
        "events":[],"state":{},"inventory":{},"flags":{"gate_open":true},
        "entities":[{"id":"player","tag":"player","position":[0,0,0]},{"id":"reward_chest","tag":"chest","position":[0,0,1]}],
        "interactions":[collect,collect]});
    let result = vm.call(&req)?;
    let batch = result["commands"].as_array().context("E_BATCH")?;
    for kind in ["item", "play", "flag", "emit"] {
        ensure!(
            batch.iter().filter(|command| command["op"] == kind).count() == 1,
            "E_COMMAND: {kind} {result}"
        );
    }
    fs::write(
        &file,
        "import { defineGame } from '@ronin/sdk';\nexport default defineGame({\n  onTick() { throw new Error('falha_mapeada'); }\n});",
    )?;
    let trap = compile()?;
    let mut failed = ronin_script::Vm::new(&trap.js, &trap.map)?;
    let error = failed.call(&req).unwrap_err().to_string();
    ensure!(
        error.contains("main.ts:3") && error.contains("falha_mapeada"),
        "E_SOURCE_MAP: {error}"
    );
    for malformed in [
        "const n: number = 'string';",
        "import fs from 'node:fs'; export default fs;",
    ] {
        fs::write(&file, malformed)?;
        ensure!(compile().is_err(), "E_COMPILE_ACCEPTED");
    }
    let generated = ronin_compiler::declarations(ronin_sdk::SDK)?;
    ensure!(generated.contains("defineGame"), "E_DTS");
    let source = ronin_project::load(root)?;
    let compiled = ronin_agent::scripts::prepare(root, &source)?;
    ensure!(
        source
            .program
            .as_ref()
            .is_some_and(|a| a.hash == compiled.hash),
        "E_BUNDLE: stale JS"
    );
    Ok(
        json!({"duplicate_interactions":result,"source_error":error,"tsc_declarations_bytes":generated.len(),
        "script_hash":compiled.hash,"sdk_hash":compiled.sdk_hash,"compile_failures":2}),
    )
}

fn player(root: &Path) -> Result<Value> {
    crate::cargo::run(&["build", "--locked", "--offline", "-p", "ronin-player"])?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("inputs.json");
    let frames = ronin_testkit::load(root, "complete_run")?.frames()?;
    fs::write(&path, serde_json::to_vec(&frames)?)?;
    let out = Command::new(crate::desktop::binary("ronin-player").canonicalize()?)
        .env_clear()
        .env("PATH", "")
        .current_dir(dir.path())
        .args(["--headless", "--json", "--expect-victory", "--root"])
        .arg(root.canonicalize()?)
        .arg("--inputs")
        .arg(path)
        .output()?;
    ensure!(
        out.status.success(),
        "E_PLAYER: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}
pub fn verify() -> Result<Value> {
    let root = Path::new("examples/courtyard");
    Ok(
        json!({"ok":true,"oracle":compare(root)?,"reload":reload(root)?,
        "compiler":compile_cases(root)?,"parameter":parameter_edit(root)?,"player_without_path":player(root)?}),
    )
}

fn parameter_edit(root: &Path) -> Result<Value> {
    let temporary = tempfile::tempdir()?;
    let dir = temporary.path().join("Pátio teste");
    crate::desktop::copy_dir(root, &dir)?;
    let entry = dir.join("src/main.ts");
    let source = fs::read_to_string(&entry)?;
    let bundle = dir.join(ronin_project::BUNDLE);
    let previous = fs::read(&bundle)?;
    fs::write(&entry, format!("{source}\nconst invalid:number='bad'"))?;
    let failure = ronin_agent::scripts::refresh(&dir, true).unwrap_err();
    ensure!(
        failure.to_string().contains("E_TYPESCRIPT") && fs::read(&bundle)? == previous,
        "E_JS_ROLLBACK: {failure:#}"
    );
    fs::write(&entry, source.replace("gate_denied", "door_requires_key"))?;
    let candidate = ronin_agent::scripts::refresh(&dir, false)?;
    ensure!(
        candidate["compiled"] == true && previous != fs::read(bundle)?,
        "E_STALE_BUNDLE"
    );
    let locked = ronin_testkit::load(&dir, "locked_gate")?;
    let mut game = Game::open(&dir, &locked.fixture, locked.seed)?;
    let mut changed = false;
    for input in locked.frames()? {
        game.step(&input)?;
        changed |= game.state.events.iter().any(|e| e == "door_requires_key");
    }
    ensure!(
        changed && !game.state.flags.gate_open,
        "E_PARAMETER: stale script"
    );
    Ok(json!({"revision":candidate,"typescript_rollback":true,"event_changed":changed}))
}
