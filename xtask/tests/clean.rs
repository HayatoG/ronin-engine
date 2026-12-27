use std::process::Command;

#[test]
fn pinned_tools_and_manifests() {
    let rust = Command::new("rustc").arg("-V").output().unwrap();
    assert!(rust.status.success());
    let version = String::from_utf8(rust.stdout).unwrap();
    let pin = include_str!("../../rust-toolchain.toml");
    assert!(pin.contains(&format!(
        "channel = \"{}\"",
        version.split_whitespace().nth(1).unwrap()
    )));
    let manifest = include_str!("../../Cargo.toml");
    assert!(manifest.contains("engine") && manifest.contains("integrations/consumer-rust"));
}
