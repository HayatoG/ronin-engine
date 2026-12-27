use serde_json::Value;
use std::process::Command;

fn invoke(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_ronin-forge"))
        .args(args)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .expect("launch ronin-forge");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn headless_capabilities_match_version() {
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        invoke(&["--version"]).trim(),
        format!("ronin-forge {version}")
    );
    let response: Value = serde_json::from_str(&invoke(&["capabilities", "--json"])).unwrap();
    assert_eq!(response["schema_version"], 1);
    assert_eq!(response["version"], version);
    assert_eq!(response["ok"], true);
    assert_eq!(response["requires_display"], false);
    let compiled = response["compiled"].as_array().unwrap();
    let available = response["available"].as_array().unwrap();
    assert!(available.iter().any(|name| name == "capabilities"));
    for name in available {
        assert!(compiled.contains(name), "uncompiled capability: {name}");
    }
}
