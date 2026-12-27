//! R17. The initial and corrected worlds share the exact same acceptance
//! scenario. No per-phase code can edit the expected events or player capsule.
use crate::creation::ronin;
use anyhow::{Context, Result, ensure};
use ronin_forge_bridge::source::RecipeSource;
use ronin_replay::Replay;
use ronin_testkit::{Run, Scenario, load};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const RECIPE: &str = "assets/source/narrow.forge.json";
const ALLOWED: [&str; 4] = [
    "assets/manifest.json",
    "assets/runtime/narrow/model.glb",
    "assets/runtime/narrow/model.ronin.json",
    RECIPE,
];

fn freeze(root: &Path) -> Result<BTreeMap<String, String>> {
    fn walk(root: &Path, dir: &Path, inventory: &mut BTreeMap<String, String>) -> Result<()> {
        for item in fs::read_dir(dir)? {
            let file = item?;
            if file.file_name() == ".ronin" {
                continue;
            }
            if file.file_type()?.is_dir() {
                walk(root, &file.path(), inventory)?;
            } else {
                ensure!(
                    file.file_type()?.is_file(),
                    "E_PATH: unexpected fixture entry"
                );
                let path = file.path();
                inventory.insert(
                    path.strip_prefix(root)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                    blake3::hash(&fs::read(path)?).to_hex().to_string(),
                );
            }
        }
        Ok(())
    }
    let mut map = BTreeMap::new();
    walk(root, root, &mut map)?;
    Ok(map)
}
fn document(root: &Path, name: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(root.join(name))?)?)
}
fn audit(
    base: &Path,
    root: &Path,
    original: &BTreeMap<String, String>,
    changes: &Value,
) -> Result<()> {
    let current = freeze(root)?;
    ensure!(
        current.keys().eq(original.keys()),
        "E_CHANGED_TEST: added or removed file"
    );
    let mut diff = vec![];
    for (key, hash) in original {
        if &current[key] != hash {
            ensure!(ALLOWED.contains(&key.as_str()), "E_CHANGED_TEST: {key}");
            diff.push(json!({"path":key,"before":hash,"after":current[key]}));
        }
    }
    ensure!(
        diff.len() == 4 && *changes == json!(diff),
        "E_DIFF: actual file identities"
    );
    let mut expected = RecipeSource::open(&base.join(RECIPE))?;
    expected.set("clear_width_m", 0.90)?;
    let actual = RecipeSource::open(&root.join(RECIPE))?;
    ensure!(
        expected.bytes() == actual.bytes(),
        "E_DIFF: unexpected recipe edits"
    );
    let mut manifest = document(base, ALLOWED[0])?;
    let row = manifest["assets"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["id"] == "narrow")
        .unwrap();
    row["source_hash"] = json!(current[RECIPE]);
    ensure!(
        manifest == document(root, ALLOWED[0])?,
        "E_DIFF: unexpected manifest edit"
    );
    let old = ronin_project::load(base)?;
    let new = ronin_project::load(root)?;
    let a = &old.assets["narrow"].bundle;
    let b = &new.assets["narrow"].bundle;
    ensure!(
        a.meshes != b.meshes
            && a.colliders != b.colliders
            && a.materials == b.materials
            && a.clips == b.clips,
        "E_DIFF: expected new geometry and colliders only"
    );
    for (id, asset) in &old.assets {
        if id != "narrow" {
            ensure!(
                asset.revision == new.assets[id].revision,
                "E_DIFF: changed {id}"
            );
        }
    }
    ronin_agent::project::check(root)?;
    Ok(())
}
fn expect_failure(root: &Path, argv: &[&str]) -> Result<Value> {
    let out = Command::new(crate::desktop::binary("ronin").canonicalize()?)
        .current_dir(root)
        .args(argv)
        .arg("--json")
        .output()?;
    let data: Value = serde_json::from_slice(&out.stdout)?;
    ensure!(
        out.status.code() == Some(4) && data["ok"] == false,
        "E_R17: {argv:?} {data}"
    );
    Ok(data)
}
fn tape(root: &Path, spec: &Scenario, digest: &Value) -> Result<Replay> {
    let mut game = ronin_game::Game::open(root, &spec.fixture, spec.seed)?;
    let mut replay = Replay::new(root, &game)?;
    for input in spec.frames()? {
        game.step(&input)?;
        replay.push(&input, &game)?;
        if game.tick() == 137 {
            replay.mark("gate contact probe")?;
        }
    }
    ensure!(
        *digest == game.sim.digest(),
        "E_R17: unexpected replay digest"
    );
    Ok(replay)
}
fn suite(root: &Path) -> Result<Value> {
    let argv = [
        "test",
        "--suite",
        "regression",
        "--scenario",
        "regression_gate",
        "--headless",
        "--seeds",
        "1",
    ];
    let failure = expect_failure(root, &[&argv[..], &["--out", ".ronin/failure"]].concat())?;
    let mut summary = document(root, ".ronin/failure/summary.json")?;
    let job = summary["results"][0].take();
    let reduced = &job["reduction"];
    ensure!(
        failure["result"]["counts"]["failure"] == 1
            && job["code"] == "E_PASSAGE_BLOCKED"
            && job["reproduced"] == true
            && reduced["assertion"] == job["assertion"]
            && reduced["diagnosis"]["passage_blocked"] == true
            && reduced["retested"] == true
            && reduced["ticks"].as_u64().unwrap_or(360) < 360,
        "E_R17: unconfirmed reduction {job}"
    );
    let timeout = expect_failure(
        root,
        &[&argv[..], &["--out", ".ronin/timed", "--timeout-ms", "1"]].concat(),
    )?;
    ensure!(
        timeout["result"]["incidents"][0]["code"] == "E_TIMEOUT",
        "E_TIMEOUT: worker was not stopped"
    );
    let clean = ronin(
        root,
        &[
            "test",
            "--suite",
            "regression",
            "--scenario",
            "locked_gate",
            "--seeds",
            "2",
            "--workers",
            "4",
            "--memory-mib",
            "512",
            "--headless",
            "--out",
            ".ronin/clean",
        ],
    )?;
    ensure!(
        clean["result"]["counts"]["pass"] == 2
            && clean["metrics"]["workers"] == 1
            && document(root, ".ronin/failure/summary.json")?["results"][0] == job,
        "E_ISOLATION"
    );
    Ok(job)
}
pub fn verify() -> Result<Value> {
    crate::cargo::run(&["build", "--offline", "--locked", "-p", "ronin-cli"])?;
    let base = Path::new("examples/courtyard");
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    crate::desktop::copy_dir(base, root)?;
    let mut test = load(root, "complete_run")?;
    let negative = load(root, "narrow_gate")?;
    test.id = "regression_gate".into();
    test.fixture = negative.fixture.clone();
    fs::write(
        root.join("tests/regression_gate.json"),
        serde_json::to_vec_pretty(&test)?,
    )?;
    let info = ronin(root, &["forge", "inspect", "--asset", "narrow"])?;
    let batch = json!({"schema_version":1,"project_id":info["result"]["project_id"],"request_id":"codex-widen-narrow-01","expected_revision":info["revision"],"operations":[
        {"op":"forge.set_parameter","asset_id":"narrow","parameter":"clear_width_m","expected_asset_revision":info["result"]["asset_revision"],"value":0.90},
        {"op":"asset.rebuild_and_bind","asset_id":"narrow","scope":"all_instances"}]});
    fs::create_dir_all(root.join("tests/fixes"))?;
    let edit = "tests/fixes/widen-door.json";
    fs::write(root.join(edit), serde_json::to_vec_pretty(&batch)?)?;
    let frozen = freeze(root)?;
    let before = Run::play(root, &test)?;
    let diagnosis = Run::play(root, &negative)?;
    ensure!(
        test.input_hash()? == negative.input_hash()?
            && before.report["code"] == "E_PASSAGE_BLOCKED"
            && diagnosis.report["ok"] == true
            && before.timeline == diagnosis.timeline
            && before.report["final"]["flags"]["gate_open"] == true,
        "E_R17: missing failing baseline"
    );
    let first = tape(root, &test, &before.report["final"]["digest"])?;
    let reduced = suite(root)?;
    let case = root.join(".ronin/failure/case-00000/reduce/reduced.replay.json");
    let shortest = Replay::read(&case)?;
    ensure!(
        shortest
            .seek(root, shortest.inputs.len() as u64, false)?
            .sim
            .digest()
            == reduced["reduction"]["digest"],
        "E_R17: reduced replay"
    );
    let plan = ronin(root, &["plan", "--batch", edit])?;
    ensure!(
        freeze(root)? == frozen
            && plan["changed"].as_array().is_some_and(|v| v
                .iter()
                .map(|r| r["path"].as_str().unwrap_or(""))
                .eq(ALLOWED)),
        "E_R17: forbidden path or early write"
    );
    let applied = ronin(root, &["apply", "--batch", edit])?;
    ensure!(
        plan["changed"] == applied["changed"]
            && plan["result"]["proposed_revision"] == applied["revision"],
        "E_R17: changed since planning"
    );
    audit(base, root, &frozen, &applied["changed"])?;
    let after = Run::play(root, &load(root, "regression_gate")?)?;
    let second = tape(root, &test, &after.report["final"]["digest"])?;
    ensure!(
        first.inputs == second.inputs
            && after.report["ok"] == true
            && first.start(root, false).is_err(),
        "E_R17: unexpected input or replay compatibility"
    );
    for k in [
        "seed",
        "controller_hash",
        "input_hash",
        "config_hash",
        "source_hash",
        "script_hash",
        "sdk_hash",
        "build_hash",
    ] {
        ensure!(first.header[k] == second.header[k], "E_CHANGED_TEST: {k}");
    }
    let i = before
        .timeline
        .iter()
        .zip(&after.timeline)
        .position(|(a, b)| a["position"] != b["position"])
        .context("E_R17: same trajectory")?;
    ensure!(
        i == 136 && after.report["final"]["flags"]["victory"] == true,
        "E_R17: first position change at {}",
        i + 1
    );
    let compared = ronin_replay::diagnosis::compare(base, &first, root, &second, true)?;
    let c = crate::regression_c::verify(root, &test)?;
    ensure!(
        c["save"]["digest"] == after.report["final"]["digest"] && c["ok"] == true,
        "E_R17: save and resume"
    );
    let merge = ronin_authoring::reconcile::verify(base)?;
    if std::env::var("RONIN_SAVE_EVIDENCE").as_deref() == Ok("1") {
        let e = match std::env::var("RONIN_EVIDENCE_MILESTONE").as_deref() {
            Ok("E17") => Path::new("../.ronin/evidence/E17/door"),
            _ => Path::new("../.ronin/evidence/E14"),
        };
        fs::create_dir_all(e)?;
        for (name, r) in [
            ("before", first.clone()),
            ("after", second),
            ("reduced", shortest),
        ] {
            fs::write(
                e.join(format!("{name}.replay.json")),
                serde_json::to_vec(&r)?,
            )?;
        }
        fs::write(
            e.join("protected.json"),
            serde_json::to_vec_pretty(&frozen)?,
        )?;
    }
    Ok(
        json!({"schema_version":1,"ok":true,"seed":test.seed,"input_hash":test.input_hash()?,"frozen_files":frozen.len()-4,
        "controller":first.header["controller"],"a":{"failed":before.report,"negative_pass":diagnosis.report["ok"],"reproduction":reduced},
        "b":{"batch":batch,"applied":applied["changed"],"passed":after.report,"first_motion":{"tick":i+1,"from":before.timeline[i]["position"],"to":after.timeline[i]["position"]},"cross_revision":compared},
        "c":c,"reconcile":merge}),
    )
}
