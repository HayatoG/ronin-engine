use serde_json::{Value, json};
use std::process::Command;

fn invoke(args: &[&str], status: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ronin"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(status),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["ok"], status == 0);
    for name in [
        "schema_version",
        "code",
        "revision",
        "changed",
        "metrics",
        "diagnostics",
        "artifacts",
        "unverified",
    ] {
        assert!(value.get(name).is_some());
    }
    value
}

#[test]
fn cpu_contract() {
    let caps = invoke(&["capabilities"], 0);
    assert!(
        caps["result"]["profiles"]
            .as_array()
            .unwrap()
            .contains(&json!("sim"))
    );
    let description = invoke(&["inspect", "--component", "Transform"], 0);
    assert_eq!(
        description["result"]["definition"]["units"]["translation"],
        "m"
    );
    let initial = invoke(&["inspect", "--entity", "player"], 0);
    assert_eq!(initial["result"]["id"], "player");
    assert_eq!(
        invoke(&["inspect", "--entity", "absent"], 4)["code"],
        "E_ENTITY"
    );
    assert_eq!(
        invoke(&["simulate", "--ticks", "1000001"], 6)["code"],
        "E_LIMIT"
    );
    assert_eq!(invoke(&["simulate", "--unknown"], 2)["code"], "E_USAGE");
}

#[test]
fn input_reaches_tick_across_processes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actions.json");
    let input = path.to_str().unwrap();
    let f = json!({"tick":184,"frame":{"movement":[0,1],"look":[0,0],"held":[]}});
    std::fs::write(&path, json!([f]).to_string()).unwrap();
    let reference = invoke(&["simulate", "--ticks", "184", "--headless"], 0);
    let run = || invoke(&["simulate", "--ticks", "184", "--input", input], 0);
    let a = run();
    assert_eq!(a, run());
    assert_eq!(a["result"]["tick"], 184);
    assert_ne!(a["revision"], reference["revision"]);
    assert_eq!(a["revision"], a["result"]["digest"]);
    std::fs::write(&path, json!([f, f]).to_string()).unwrap();
    assert_eq!(
        invoke(&["simulate", "--ticks", "184", "--input", input], 2)["code"],
        "E_INPUT"
    );
}

#[test]
fn documented_discovery_and_local_config() {
    let schema = invoke(&["schema", "ronin_query"], 0);
    assert_eq!(schema["result"]["inputSchema"]["type"], "object");
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let config = invoke(
        &[
            "codex-config",
            "--root",
            path,
            "--executable",
            env!("CARGO_BIN_EXE_ronin"),
        ],
        0,
    );
    let example = config["result"]["toml"].as_str().unwrap();
    assert!(example.contains("--stdio") && example.contains("cwd = ") && example.contains("ronin"));
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
    let completion = Command::new(env!("CARGO_BIN_EXE_ronin"))
        .args(["completions", "zsh"])
        .output()
        .unwrap();
    assert!(
        completion.status.success()
            && String::from_utf8(completion.stdout)
                .unwrap()
                .contains("rpc")
    );
}
