//! Original metric recipes for the courtyard. Generated into the caller's
//! private project staging directory. Distribution uses only baked data.
mod garden;
use anyhow::{Result, ensure};
use ronin_forge::bake::{self, BakeProfile};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn block(mat: &str, size: [f32; 3], pos: [f32; 3]) -> Value {
    json!({"kind":"box","material":mat,"size":size,"pivot":pos})
}
fn row(mut base: Value, count: usize, step: [f32; 3]) -> Value {
    base["array"] = json!({"kind":"linear","count":count,"step":step});
    base
}
fn spin(mut base: Value, radians: f32) -> Value {
    base["rotation"] = json!(glam::Quat::from_rotation_z(radians).to_array());
    base
}
fn model(id: &str) -> Value {
    let mut n = json!({});
    match id {
        "garden" => garden::compose(&mut n),
        "key" => {
            n["shaft"] = block("gold", [0.072, 0.41, 0.07], [0., 0.76, 0.]);
            n["teeth"] = row(
                block("gold", [0.14, 0.05, 0.07], [0.065, 0.60, 0.]),
                2,
                [0., 0.09, 0.],
            );
            n["jewel"] = spin(
                block("jade", [0.115, 0.115, 0.1], [0., 1.11, 0.]),
                std::f32::consts::FRAC_PI_4,
            );
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                n[format!("ring_{i}")] = spin(
                    block(
                        "gold",
                        [0.155, 0.048, 0.08],
                        [-0.156 * a.sin(), 1.11 + 0.156 * a.cos(), 0.],
                    ),
                    a,
                );
            }
        }
        "altar" => {
            n["plinth"] = block("stone", [1.5, 0.14, 1.25], [0., 0.07, 0.]);
            n["feet"] = row(
                block("red", [0.18, 0.7, 0.78], [-0.43, 0.49, 0.]),
                2,
                [0.86, 0., 0.],
            );
            n["beam"] = block("wood", [1.08, 0.14, 0.42], [0., 0.49, 0.]);
            n["offering"] = block("red", [1.65, 0.11, 1.12], [0., 0.89, 0.]);
            n["rim"] = block("gold", [1.67, 0.035, 1.14], [0., 0.954, 0.]);
            n["tablet"] = block("wood", [0.62, 0.92, 0.14], [0., 1.435, -0.25]);
            n["crest"] = spin(
                block("gold", [0.315, 0.315, 0.03], [0., 1.50, -0.16]),
                std::f32::consts::FRAC_PI_4,
            );
            n["inlay"] = spin(
                block("jade", [0.185, 0.185, 0.032], [0., 1.50, -0.13]),
                std::f32::consts::FRAC_PI_4,
            );
            n["candles"] = row(
                block("paper", [0.13, 0.32, 0.13], [-0.53, 1.12, 0.23]),
                2,
                [1.06, 0., 0.],
            );
        }
        "floor" => {
            n["base"] = block("slate", [12., 0.28, 18.], [0., -0.154, -1.]);
            for i in 0..9 {
                let x = (i - 4) as f32 * 1.33;
                let mat = match i {
                    4 => "stone",
                    3 | 5 => "pearl",
                    0 | 8 => "jade",
                    _ => "blue",
                };
                n[format!("paving_{i}")] = row(
                    block(mat, [1.305, 0.024, 0.976], [x, -0.012, -9.5]),
                    18,
                    [0., 0., 1.],
                );
            }
        }
        "wall" => {
            n["panel"] = block("cream", [5.36, 2.46, 0.22], [0., 1.23, 0.]);
            n["base"] = block("slate", [5.36, 0.42, 0.36], [0., 0.21, 0.]);
            n["posts"] = row(
                block("red", [0.16, 2.58, 0.33], [-2.55, 1.29, 0.]),
                4,
                [1.7, 0., 0.],
            );
            n["beam"] = block("wood", [5.4, 0.16, 0.38], [0., 2.28, 0.]);
            n["frieze"] = block("gold", [5.35, 0.05, 0.35], [0., 0.49, 0.]);
            n["eaves"] = block("tile", [5.42, 0.16, 0.78], [0., 2.55, 0.]);
            n["crown"] = block("tile", [5.36, 0.13, 0.36], [0., 2.7, 0.]);
            n["tiles"] = row(
                block("blue", [0.045, 0.034, 0.78], [-2.6, 2.625, 0.]),
                27,
                [0.2, 0., 0.],
            );
            n["lanterns"] = row(
                block("paper", [0.29, 0.54, 0.25], [-1.7, 1.78, 0.29]),
                3,
                [1.7, 0., 0.],
            );
            n["caps"] = row(
                block("wood", [0.35, 0.09, 0.31], [-1.7, 2.08, 0.29]),
                3,
                [1.7, 0., 0.],
            );
            n["cords"] = row(
                block("red", [0.034, 0.24, 0.034], [-1.7, 1.40, 0.29]),
                3,
                [1.7, 0., 0.],
            );
        }
        _ => unreachable!(),
    }
    json!({"schema_version":1,"materials":{
        "wine":[0.43,0.044,0.092,1],"coral":[0.85,0.145,0.19,1],"sakura":[1,0.42,0.4,1],
        "bark":[0.072,0.033,0.03,1],"pine":[0.015,0.088,0.055,1],"leaf":[0.17,0.47,0.27,1],"white":[1,0.92,0.84,1],
        "gold":[0.95,0.57,0.085,1],"stone":[0.44,0.40,0.35,1],"pearl":[0.30,0.32,0.33,1],
        "blue":[0.15,0.21,0.26,1],"tile":[0.03,0.058,0.082,1],"jade":[0.04,0.32,0.24,1],
        "slate":[0.055,0.076,0.103,1],"red":[0.47,0.044,0.021,1],"wood":[0.13,0.043,0.019,1],
        "cream":[0.67,0.56,0.4,1],"paper":[1,0.52,0.14,1]},"nodes":n})
}

pub fn install(root: &Path) -> Result<Vec<Value>> {
    publish(root, &["key", "altar", "floor", "wall", "garden"])
}

/// Open playing area. The garden supplies the perimeter walls and trees
/// beyond the paved floor. Neither recipe contains an interaction.
pub fn install_environment(root: &Path) -> Result<Vec<Value>> {
    publish(root, &["floor", "garden"])
}

fn publish(root: &Path, ids: &[&str]) -> Result<Vec<Value>> {
    fs::create_dir_all(root.join("assets/source"))?;
    fs::create_dir_all(root.join("assets/runtime"))?;
    let mut entries = vec![];
    for &id in ids {
        let bytes = serde_json::to_vec_pretty(&model(id))?;
        let source = format!("assets/source/{id}.forge.json");
        let out = format!("assets/runtime/{id}");
        ensure!(
            !root.join(&source).exists(),
            "E_CONFLICT: existing model {id}"
        );
        fs::write(root.join(&source), &bytes)?;
        bake::publish(
            &root.join(&source),
            &BakeProfile::named("game-static")?,
            &root.join(&out),
        )?;
        entries.push(json!({"id":id,"source":source,"source_hash":ronin_forge::hash(&bytes),"profile":"game-static","license":"LicenseRef-Ronin-Local","glb":format!("{out}/model.glb"),"manifest":format!("{out}/model.ronin.json")}));
    }
    Ok(entries)
}

#[test]
fn all_models_publish() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let models = install(tmp.path())?;
    assert_eq!(models.len(), 5);
    assert!(install(tmp.path()).is_err());
    Ok(())
}
