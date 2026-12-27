//! Identify the deterministic runtime separately from its CLI, player or test host.
use std::{env, fs, path::Path, process::Command};

fn feed(hasher: &mut blake3::Hasher, data: &[u8]) {
    hasher.update(&(data.len() as u64).to_le_bytes());
    hasher.update(data);
}

fn hash_tree(hasher: &mut blake3::Hasher, path: &Path) {
    if path.is_dir() {
        let mut entries = fs::read_dir(path)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for entry in entries {
            hash_tree(hasher, &entry);
        }
    } else {
        feed(hasher, path.to_str().unwrap().replace('\\', "/").as_bytes());
        feed(hasher, &fs::read(path).unwrap());
    }
}

fn main() {
    let mut build = blake3::Hasher::new();
    for field in [
        "TARGET",
        "PROFILE",
        "OPT_LEVEL",
        "DEBUG",
        "CARGO_CFG_TARGET_FEATURE",
        "CARGO_ENCODED_RUSTFLAGS",
    ] {
        let value = env::var(field).unwrap_or_default();
        feed(&mut build, value.as_bytes());
        if field == "TARGET" || field == "PROFILE" {
            println!("cargo::rustc-env=RONIN_{field}={value}");
        }
    }
    let compiler = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-vV")
        .output()
        .unwrap();
    assert!(compiler.status.success());
    feed(&mut build, &compiler.stdout);
    for file in ["../../Cargo.lock", "../../Cargo.toml"] {
        println!("cargo::rerun-if-changed={file}");
        hash_tree(&mut build, Path::new(file));
    }
    for package in [
        "../ronin-core",
        "../ronin-game",
        "../ronin-physics",
        "../ronin-sim",
        "../ronin-world",
        "../ronin-animation",
        "../ronin-script",
        "../ronin-project",
        "../ronin-scene",
        "../ronin-assets",
        "../../../crates/ronin-asset",
        "../../../crates/ronin-asset-io",
    ] {
        for path in ["src", "Cargo.toml"] {
            let path = Path::new(package).join(path);
            println!("cargo::rerun-if-changed={}", path.display());
            hash_tree(&mut build, &path);
        }
    }
    println!(
        "cargo::rustc-env=RONIN_BUILD_HASH={}",
        build.finalize().to_hex()
    );
}
