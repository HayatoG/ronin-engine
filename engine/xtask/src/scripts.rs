use anyhow::{Context, Result, ensure};

use ronin_game::Game;
use ronin_project::Program;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn compare(root: &Path) -> Result<Vec<Value>> {
    let project = ronin_project::load(root)?;
    ensure!(
        project.language == "typescript" && project.program.is_some(),
        "E_SCRIPT_STALE"
    );
    let mut runs = Vec::new();
    for name in ["locked_gate", "narrow_gate", "complete_run"] {
        let scenario = ronin_testkit::load(root, name)?;
        let mut oracle = project.clone();
        oracle.language = "rust".into();
        oracle.program = None;
        let mut rust = Game::from_project(root, oracle, &scenario.fixture, scenario.seed)?;
        let mut ts = Game::from_project(root, project.clone(), &scenario.fixture, scenario.seed)?;
        let mut events = vec![];
        let mut timeline = vec![];
        for input in scenario.frames()? {
            rust.step(&input)?;
            ts.step(&input)?;
            let a = &ts.state;
            let b = &rust.state;
            ensure!(
                a.events == b.events
                    && a.flags == b.flags
                    && a.inventory == b.inventory
                    && a.position == b.position
                    && a.gate_ticks == b.gate_ticks
                    && a.lid_ticks == b.lid_ticks,
                "E_ORACLE: {name} at {} {:?} vs {:?}",
                ts.tick(),
                a,
                b
            );
            if !a.events.is_empty() {
                events.push(json!({"tick":ts.tick(),"events":a.events}));
            }
            timeline.push(ts.snapshot());
        }
        ensure!(
            scenario.evaluate(&timeline)?["ok"] == true,
            "E_SCENARIO: {name}"
        );
        let metrics = ts.script_metrics();
        ensure!(
            metrics["calls"] == ts.tick() && rust.script_metrics()["language"] == "rust",
            "E_DOUBLE_EXECUTION"
        );
        runs.push(json!({"name":name,"ticks":ts.tick(),"events":events,"vm":metrics}));
    }
    Ok(runs)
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
            "return {commands:Array(129).fill({op:'flag',key:'a',value:true})}",
            "E_SCRIPT_LIMIT",
        ),
        (
            "return {commands:[{op:'hide',entity:'key'}]}",
            "E_MIGRATION",
        ),
        (
            "return {commands:req.phase==='migrate'?[]:[{op:'flag',key:'chest_open',value:true},{op:'item',item:'seal',entity:'player',delta:-1}]}",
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
    let install=game.reload_script(command("return {commands:req.phase==='migrate'?[{op:'set',key:'bonus',value:7}]:[{op:'objective',text:'Bônus '+req.state.bonus}]}"),&frames[24])?;
    ensure!(
        game.state.objective.as_deref() == Some("Bônus 7") && game.tick() == 25,
        "E_MIGRATION: {install}"
    );
    // Fail on a later moving tick after a successful activation.
    let delayed = command(
        "return {commands:req.phase==='migrate'||req.tick===26?[]:[{op:'flag',key:'chest_open',value:true},{op:'item',entity:'player',item:'seal',delta:-1}]}",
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
    let req = json!({"phase":"tick","tick":1,"seed":48291,"actor":"player",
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
