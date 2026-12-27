//! Out-of-workspace clients with mutually exclusive dependency graphs. Check
//! values produced by each process, not just the success of its own test suite.
use anyhow::{Context, Result, bail, ensure};
use ronin_asset::AssetBundle;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const MANIFEST: &str = "integrations/consumer-rust/Cargo.toml";
const TOLERANCE: f64 = 1e-5;
#[derive(Default)]
struct Comparison {
    values: u64,
    floats: u64,
    max: f64,
    largest: String,
}
impl Comparison {
    fn compare(&mut self, a: &Value, b: &Value, path: &str) -> Result<()> {
        match (a, b) {
            (Value::Array(x), Value::Array(y)) => {
                ensure!(x.len() == y.len(), "array length differs at {path}");
                for (i, (left, right)) in x.iter().zip(y).enumerate() {
                    let id = left["id"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| i.to_string());
                    self.compare(left, right, &format!("{path}/{id}"))?;
                }
            }
            (Value::Object(x), Value::Object(y)) => {
                ensure!(x.len() == y.len(), "field count differs at {path}");
                for (k, v) in x {
                    let field = format!("{path}/{k}");
                    self.compare(
                        v,
                        y.get(k).with_context(|| format!("missing {field}"))?,
                        &field,
                    )?;
                }
            }
            (Value::Number(x), Value::Number(y)) if x.is_f64() && y.is_f64() => {
                self.floats += 1;
                let delta = (x.as_f64().context("unrepresentable float")?
                    - y.as_f64().context("unrepresentable float")?)
                .abs();
                if delta > self.max {
                    self.max = delta;
                    self.largest = path.into();
                }
                ensure!(
                    delta <= TOLERANCE,
                    "consumer divergence {path}: {x} versus {y}"
                );
            }
            _ => {
                ensure!(a == b, "different value at {path}: {a} versus {b}");
                self.values += 1;
            }
        }
        Ok(())
    }
}

fn command(action: &str, feature: &str) -> Result<Vec<u8>> {
    let mut cargo = Command::new("cargo");
    cargo.args([
        action,
        "--quiet",
        "--locked",
        "--manifest-path",
        MANIFEST,
        "--no-default-features",
        "--features",
        feature,
    ]);
    if action == "tree" {
        cargo.args(["-e", "normal"]);
    }
    let result = cargo.output()?;
    ensure!(
        result.status.success(),
        "consumer {feature} {action}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result.stdout)
}

fn graph(tree: &str, feature: &str) -> Result<()> {
    let crates: std::collections::BTreeSet<_> = tree
        .split_whitespace()
        .filter(|s| s.starts_with("ronin-"))
        .collect();
    ensure!(
        crates.contains("ronin-asset") && crates.contains("ronin-consumer"),
        "missing portable contract"
    );
    if feature == "runtime" {
        ensure!(crates.contains("ronin-asset-io"), "missing runtime loader");
        for name in crates {
            ensure!(
                matches!(name, "ronin-asset" | "ronin-asset-io" | "ronin-consumer"),
                "runtime imports {name}"
            );
        }
        for forbidden in [
            "wgpu", "winit", "clap", "rmcp", "bevy_ecs", "rapier3d", "tokio",
        ] {
            ensure!(
                !tree.split_whitespace().any(|x| x == forbidden),
                "runtime imports {forbidden}"
            );
        }
    } else {
        ensure!(crates.contains("ronin-forge"), "missing in-memory facade");
    }
    Ok(())
}
fn capture(feature: &str, out: &Path) -> Result<Value> {
    let tree = String::from_utf8(command("tree", feature)?)?;
    graph(&tree, feature)?;
    let root = std::env::current_dir()?;
    let portable = tree.replace(&*root.to_string_lossy(), ".");
    fs::write(out.join(format!("{feature}-tree.txt")), portable)?;
    let result = command("test", feature)?;
    ensure!(
        String::from_utf8_lossy(&result)
            .lines()
            .any(|l| l.starts_with("test result: ok.")
                && !l.starts_with("test result: ok. 0 passed")),
        "empty test suite for {feature}"
    );
    fs::write(out.join(format!("{feature}-tests.log")), result)?;
    let report = command("run", feature)?;
    ensure!(
        !report.is_empty() && report.len() < 32 << 20,
        "invalid snapshot size"
    );
    let value: Value = serde_json::from_slice(&report).context("invalid consumer snapshot")?;
    fs::write(out.join(format!("{feature}.json")), report)?;
    Ok(value)
}
pub fn run(path: &Path) -> Result<()> {
    let dir = xtask::output_dir(path)?;
    let runtime = capture("runtime", &dir)?;
    let author = capture("authoring", &dir)?;
    let mut scenes = json!({});
    for key in ["chest", "door", "narrow", "hero"] {
        let mut cmp = Comparison::default();
        let a = &runtime[key];
        let b = &author[key];
        let asset: AssetBundle =
            serde_json::from_value(a["bundle"].clone()).with_context(|| format!("bundle {key}"))?;
        asset.validate()?;
        if a["poses"].is_null()
            || a["bounds"].is_null()
            || asset.clips.is_empty()
            || asset.lods.is_empty()
            || asset.colliders.is_empty()
        {
            bail!("missing consumer coverage in {key}");
        }
        for clip in &asset.clips {
            let samples = a["poses"][&clip.id].as_array().context("missing samples")?;
            ensure!(samples.len() == 5, "incomplete pose sequence");
            for (i, s) in samples.iter().enumerate() {
                ensure!(
                    (s["time"].as_f64().context("missing sample time")?
                        - i as f64 * 0.25 * f64::from(clip.duration()))
                    .abs()
                        <= TOLERANCE,
                    "invalid sample time"
                );
                for node in &asset.nodes {
                    ensure!(
                        s["matrices"][&node.id]
                            .as_array()
                            .is_some_and(|m| m.len() == 16),
                        "missing world matrix for {}",
                        node.id
                    );
                }
            }
        }
        if key == "hero" {
            ensure!(
                a["textures"]["Corners"]["base"]["corners_rgba"]
                    == json!([
                        [255, 0, 0, 255],
                        [0, 255, 0, 255],
                        [0, 0, 255, 255],
                        [255, 255, 0, 255]
                    ]),
                "texture orientation changed"
            );
        }
        if key == "chest" {
            let reload = &a["reload"];
            ensure!(
                reload["invalid_rejected"] == true
                    && reload["changes"]["preserved"]
                        .as_array()
                        .is_some_and(|v| v.len() == 2)
                    && reload["changes"]["removed"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                    && reload["changes"]["incompatible"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty()),
                "incomplete reload proof"
            );
        }
        cmp.compare(a, b, key)?;
        ensure!(cmp.floats > 0 && cmp.values > 0, "empty comparison");
        scenes[key] = json!({"revision":asset.revision,"exact_fields":cmp.values,"floating_fields":cmp.floats,
            "max_abs_error":cmp.max,"max_error_path":cmp.largest,"nodes":asset.nodes.len(),"meshes":asset.meshes.len(),
            "lods":asset.lods.len(),"colliders":asset.colliders.len(),"clips":asset.clips.len()});
    }
    let result = json!({"ok":true,"tolerance":TOLERANCE,"scenes":scenes,"runtime_tree":"runtime-tree.txt","authoring_tree":"authoring-tree.txt",
        "client_lock_blake3":ronin_forge::hash(&fs::read("integrations/consumer-rust/Cargo.lock")?)});
    fs::write(dir.join("parity.json"), serde_json::to_vec_pretty(&result)?)?;
    println!("{}", json!({"ok":true,"evidence":dir,"result":result}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_tolerance_on_ids_or_integer_indices() {
        let a = json!({"mesh":3,"id":"door","position":0.125});
        let mut cmp = Comparison::default();
        let mut b = a.clone();
        b["position"] = json!(0.125001);
        cmp.compare(&a, &b, "test").unwrap();
        for (k, v) in [
            ("position", json!(0.126)),
            ("id", json!("gate")),
            ("mesh", json!(4)),
        ] {
            let mut bad = b.clone();
            bad[k] = v;
            assert!(cmp.compare(&a, &bad, "test").is_err());
        }
        assert!(
            graph(
                "ronin-consumer ronin-asset ronin-asset-io ronin-forge",
                "runtime"
            )
            .is_err()
        );
    }
}
