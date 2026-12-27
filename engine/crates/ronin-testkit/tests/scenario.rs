use anyhow::Result;
use ronin_testkit::{Scenario, load};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn locked_gate() -> Result<Scenario> {
    load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard"),
        "locked_gate",
    )
}

fn samples(ticks: u64) -> Vec<Value> {
    (1..=ticks)
        .map(|tick| {
            json!({
                "tick":tick,
                "flags":{"gate_open":false,"chest_open":false,"victory":false,"crossed":false},
                "inventory":{"key":0,"seal":0},
                "events":[], "position":[0.0,0.0,1.0], "contacts":[]
            })
        })
        .collect()
}

#[test]
fn locked_gate_template_checks_press_release_and_all_assertions() -> Result<()> {
    let gate = locked_gate()?;
    let frames = gate.frames()?;
    assert_eq!(frames.len(), 120);
    assert!(frames[9].edges(&frames[8]).pressed.contains("interact"));
    assert!(frames[10].edges(&frames[9]).released.contains("interact"));
    assert_eq!(frames.iter().filter(|f| !f.held.is_empty()).count(), 1);
    let mut trace = samples(gate.max_ticks);
    trace[9]["events"] = json!(["gate_denied"]);
    let good = gate.evaluate(&trace)?;
    assert_eq!(good["ok"], true);
    assert_eq!(good["code"], "OK");
    assert_eq!(good["assertions"].as_array().unwrap().len(), 5);
    trace[9]["events"] = json!(["gate_denied", "gate_denied", "victory"]);
    trace.last_mut().unwrap()["flags"]["gate_open"] = true.into();
    let failed = gate.evaluate(&trace)?;
    assert_eq!(failed["code"], "E_ASSERTION");
    assert_eq!(failed["assertions"][0]["actual"], 2);
    assert_eq!(failed["assertions"][1]["actual"], true);
    assert_eq!(failed["assertions"][2]["actual"], 1);
    assert!(
        failed["assertions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["ok"] == false)
    );
    Ok(())
}

fn scenario() -> Value {
    json!({
        "schema_version":1,"id":"narrow_gate","fixture":"narrow_gate",
        "seed":48291,"max_ticks":6,
        "inputs":[
            {"tick":1,"action":"move_y","value":1},
            {"tick":2,"action":"move_x","value":-0.5},
            {"tick":2,"action":"interact","value":1},
            {"tick":5,"action":"interact","value":0},
            {"tick":6,"action":"move_y","value":0}
        ],
        "assertions":[
            {"kind":"contact_seen","entity":"gate_frame","equals":true,"from_tick":3,"to_tick":4},
            {"kind":"flag_at_tick","name":"gate_open","tick":3,"equals":true},
            {"kind":"flag_at_end","name":"crossed","equals":false},
            {"kind":"event_count","name":"opened","equals":1,"from_tick":2,"to_tick":3},
            {"kind":"inventory_at_end","name":"seal","equals":0},
            {"kind":"contact_seen","name":"gate_frame/pillar_right","equals":false,"to_tick":3}
        ]
    })
}

#[test]
fn actions_persist_and_hash_compares_the_expanded_input_only() -> Result<()> {
    let narrow: Scenario = serde_json::from_value(scenario())?;
    let frames = narrow.frames()?;
    assert_eq!(frames[0].movement, [0., 1.]);
    assert_eq!(frames[3].movement, [-0.5, 1.]);
    assert_eq!(frames[5].movement, [-0.5, 0.]);
    assert!(frames[3].held.contains("interact"));
    assert!(frames[3].edges(&frames[2]).pressed.is_empty());
    assert!(!frames[4].held.contains("interact"));
    let mut wide = narrow.clone();
    wide.id = "complete_run".into();
    wide.fixture = "courtyard".into();
    wide.assertions.remove(0);
    wide.inputs.reverse();
    let baseline = narrow.input_hash()?;
    assert_eq!(baseline, ronin_core::digest(&frames)?);
    assert_eq!(baseline, wide.input_hash()?);
    wide.inputs[0].value = 0.5;
    assert_ne!(baseline, wide.input_hash()?);
    Ok(())
}

#[test]
fn blocked_diagnostic_needs_gate_contact_in_the_inclusive_window() -> Result<()> {
    let run: Scenario = serde_json::from_value(scenario())?;
    let mut trace = samples(6);
    trace[2]["events"] = json!(["opened"]);
    trace[3]["events"] = json!(["opened"]); // Outside the assertion's window.
    trace[2]["flags"]["gate_open"] = true.into();
    trace[1]["contacts"] = json!(["gate_frame/pillar_left"]);
    trace[2]["contacts"] = json!(["floor", "gate_frame_extra/pillar_left"]);
    let failure = run.evaluate(&trace)?;
    assert_eq!(failure["ok"], false);
    assert_eq!(failure["assertions"][0]["actual"], false);
    trace[3]["contacts"] = json!(["floor", "gate_frame/pillar_right"]);
    let diagnostic = run.evaluate(&trace)?;
    assert_eq!(diagnostic["ok"], true, "{diagnostic}");
    assert_eq!(diagnostic["assertions"][0]["first_contact"]["tick"], 4);
    assert_eq!(
        diagnostic["assertions"][0]["first_contact"]["name"],
        "gate_frame/pillar_right"
    );
    trace[5]["flags"]["crossed"] = true.into();
    assert_eq!(run.evaluate(&trace)?["ok"], false);
    Ok(())
}

#[test]
fn missing_observations_never_pass_negative_expectations() -> Result<()> {
    let run: Scenario = serde_json::from_value(scenario())?;
    assert!(run.evaluate(&samples(5)).is_err());
    for (tick, field) in [(1, "contacts"), (2, "position"), (3, "tick"), (4, "events")] {
        let mut trace = samples(6);
        trace[tick][field] = Value::Null;
        assert!(run.evaluate(&trace).is_err());
    }
    let mut trace = samples(6);
    trace[5]["tick"] = 5.into();
    assert!(run.evaluate(&trace).is_err());
    let mut trace = samples(6);
    trace[5]["flags"].as_object_mut().unwrap().remove("crossed");
    assert!(run.evaluate(&trace).is_err());
    Ok(())
}

#[test]
fn invalid_inputs_privileged_actions_and_invalid_ranges_are_rejected() -> Result<()> {
    let mut bad = scenario();
    bad["inputs"][0]["action"] = "teleport".into();
    assert!(serde_json::from_value::<Scenario>(bad).is_err());
    for (pointer, value) in [
        ("/inputs/3/value", json!(1)),
        ("/assertions/0/entity", Value::Null),
        ("/schema_version", json!(2)),
        ("/max_ticks", json!(1801)),
        ("/max_ticks", json!(0)),
        ("/inputs/0/tick", json!(0)),
        ("/inputs/1/tick", json!(7)),
        ("/inputs/0/value", json!(1.2)),
        ("/inputs/2/value", json!(0.5)),
        ("/inputs/2/action", json!("move_x")),
        ("/assertions/0/to_tick", json!(2)),
        ("/assertions/1/tick", json!(0)),
        ("/assertions/3/from_tick", json!(7)),
        ("/assertions", json!([])),
    ] {
        let mut invalid = scenario();
        *invalid.pointer_mut(pointer).unwrap() = value;
        let invalid: Scenario = serde_json::from_value(invalid)?;
        assert!(invalid.frames().is_err(), "{pointer}");
        assert!(invalid.evaluate(&samples(6)).is_err());
    }
    let mut invalid = locked_gate()?;
    invalid.inputs[0].value = f32::NAN;
    assert!(invalid.input_hash().is_err());
    Ok(())
}

#[test]
fn files_are_local_and_named_and_schema_roundtrips() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join("tests"))?;
    let path = root.path().join("tests/other.json");
    fs::write(&path, serde_json::to_vec(&scenario())?)?;
    assert!(load(root.path(), "../tests/other").is_err());
    assert!(load(root.path(), "other").is_err());
    fs::rename(path, root.path().join("tests/narrow_gate.json"))?;
    let loaded = load(root.path(), "narrow_gate")?;
    assert_eq!(
        serde_json::to_value(&loaded)?["assertions"],
        scenario()["assertions"]
    );
    let schema = schemars::schema_for!(Scenario);
    assert_eq!(
        schema.get("additionalProperties"),
        Some(&Value::Bool(false))
    );
    Ok(())
}

#[test]
fn temporary_open_and_early_denial_must_fail() -> Result<()> {
    let gate = locked_gate()?;
    let mut trace = samples(120);
    trace[9]["events"] = json!(["gate_denied"]);
    trace[23]["flags"]["gate_open"] = json!(true);
    assert_eq!(gate.evaluate(&trace)?["ok"], false);
    trace[23]["flags"]["gate_open"] = json!(false);
    trace[9]["events"] = json!([]);
    trace[3]["events"] = json!(["gate_denied"]);
    assert_eq!(gate.evaluate(&trace)?["ok"], false);
    trace[4]["events"] = json!(["victory "]);
    assert!(gate.evaluate(&trace).is_err());
    Ok(())
}

#[test]
fn script_assertions_use_only_final_custom_values_and_default_missing_entries() -> Result<()> {
    let mut doc = scenario();
    doc["assertions"] = json!([
        {"kind":"item_at_end","name":"gem","equals":3},
        {"kind":"custom_flag_at_end","name":"lit","equals":true},
        {"kind":"item_at_end","name":"coin","equals":0},
        {"kind":"custom_flag_at_end","name":"alarm","equals":false}
    ]);
    let run: Scenario = serde_json::from_value(doc.clone())?;
    assert_eq!(serde_json::to_value(&run)?["assertions"], doc["assertions"]);
    let mut trace = samples(run.max_ticks);
    trace[4]["items"] = json!({"coin":5});
    trace[4]["custom_flags"] = json!({"alarm":true});
    let report = run.evaluate(&trace)?;
    assert_eq!(report["code"], "E_ASSERTION");
    assert_eq!(report["assertions"][0]["actual"], 0);
    assert_eq!(report["assertions"][1]["actual"], false);
    trace[5]["items"] = json!({"gem":3});
    trace[5]["custom_flags"] = json!({"lit":true});
    let report = run.evaluate(&trace)?;
    assert_eq!(report["code"], "OK");
    for row in report["assertions"].as_array().unwrap() {
        assert_eq!(row["from_tick"], run.max_ticks);
        assert_eq!(row["to_tick"], run.max_ticks);
        assert_eq!(row["actual"], row["equals"]);
    }
    Ok(())
}

#[test]
fn defaults_do_not_hide_bad_observations_or_typos_in_fixed_fields() -> Result<()> {
    let mut doc = scenario();
    doc["assertions"] = json!([
        {"kind":"item_at_end","name":"coin","equals":0},
        {"kind":"custom_flag_at_end","name":"alarm","equals":false}
    ]);
    let run: Scenario = serde_json::from_value(doc.clone())?;
    for (field, bad) in [
        ("items", json!({"coin":-1})),
        ("items", json!({"coin":4294967296_u64})),
        ("custom_flags", json!({"alarm":0})),
        ("custom_flags", Value::Null),
    ] {
        let mut trace = samples(run.max_ticks);
        trace[0][field] = bad;
        let err = run.evaluate(&trace).unwrap_err();
        assert!(err.to_string().contains("E_SNAPSHOT"));
    }
    for assertion in [
        json!({"kind":"inventory_at_end","name":"seel","equals":0}),
        json!({"kind":"flag_at_end","name":"gate_opne","equals":false}),
    ] {
        doc["assertions"] = json!([assertion]);
        let fixed: Scenario = serde_json::from_value(doc.clone())?;
        let mut trace = samples(fixed.max_ticks);
        trace[5]["items"] = json!({"seel":0});
        trace[5]["custom_flags"] = json!({"gate_opne":false});
        let err = fixed.evaluate(&trace).unwrap_err();
        assert!(err.to_string().contains("E_SNAPSHOT"));
    }
    Ok(())
}
