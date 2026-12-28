//! Closed component catalog. Internal ECS entities and derived global matrices
//! cannot be written through a document or a gameplay command.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::sync::OnceLock;

pub fn registry() -> &'static Value {
    static TYPES: OnceLock<Value> = OnceLock::new();
    TYPES.get_or_init(||{
        let mut catalog=json!({
            "Transform":{"defaults":crate::Transform::default(),"units":{"translation":"m","scale":"factor","rotation_xyzw":"unit quaternion"},"write":"SetTransform"},
            "Parent":{"defaults":{"entity":null},"references":{"entity":"entity"},"write":"Reparent"},
            "Renderable":{"defaults":{"asset":""},"references":{"asset":"asset"}},
            "Collider":{"defaults":{"source":"asset"},"choices":{"source":["asset","box","sphere","capsule","convex"]}},
            "RigidBody":{"defaults":{"kind":"static","mass_kg":1.0},"choices":{"kind":["static","dynamic","kinematic"]},
                "units":{"mass_kg":"kg"},"ranges":{"mass_kg":[0.000001,1e12]}},
            "Camera":{"defaults":{"fov_deg":60.0,"near_m":0.1,"far_m":1000.0,"follow":null},
                "units":{"fov_deg":"deg","near_m":"m","far_m":"m"},"ranges":{"fov_deg":[1,179],"near_m":[0.00001,1e8],"far_m":[0.00001,1e8]},
                "references":{"follow":"entity"},"visual":true},
            "Light":{"defaults":{"intensity":1.0,"color":[1.0,1.0,1.0]},"ranges":{"intensity":[0,1e9],"color":[0,1]},
                "units":{"intensity":"relative","color":"linear RGB"},"visual":true},
            "Animator":{"defaults":{"clip":"","autoplay":false},"references":{"clip":"clip"}},
            "Interaction":{"defaults":{"action":"","range_m":1.5,"target":null},"ranges":{"range_m":[0,1e6]},
                "references":{"target":"entity"},"units":{"range_m":"m"}},
            "InteractionPolicy":{"defaults":{"aim_height_m":1.0,"disabled_by":null},
                "ranges":{"aim_height_m":[-1e6,1e6]},"units":{"aim_height_m":"m"}},
            "Passage":{"defaults":{"center_m":[0,0,0],"half_extents_m":[0.5,1,0.5],
                    "left_part":null,"right_part":null,"direction":"forward"},
                "choices":{"direction":["forward","reverse","both"]},
                "ranges":{"center_m":[-1e6,1e6],"half_extents_m":[0.000001,1e6]},
                "units":{"center_m":"m","half_extents_m":"m"}},
            "Surface":{"defaults":{"boundary":"boundary"}},
            "StateMachine":{"version":1,"defaults":{"version":1,"state":"idle","pending":null,"listen":null,"owned":false}},
            "Script":{"defaults":{"module":""},"references":{"module":"module"}},
            "Tag":{"defaults":{"value":""}}
        });
        for entry in catalog.as_object_mut().unwrap().values_mut(){
            let fields=entry["defaults"].as_object().unwrap();
            entry["editable"]=json!(fields.keys().collect::<Vec<_>>());
            entry["persistent"]=json!(true);
            entry["authoritative"]=json!(entry["visual"]!=true);
        }
        catalog
    })
}

pub(super) fn valid(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}

fn number(value: &Value, range: &Value) -> Result<Value> {
    let n = value.as_f64().context("E_COMPONENT: expected number")?;
    ensure!(
        range[0].as_f64().is_some_and(|min| n >= min)
            && range[1].as_f64().is_some_and(|max| n <= max),
        "E_COMPONENT: value outside supported range"
    );
    Ok(json!(if n == 0. { 0. } else { n }))
}

pub(super) fn prepare(name: &str, value: &mut Value) -> Result<()> {
    let ty = registry()
        .get(name)
        .with_context(|| format!("E_COMPONENT: unknown {name}"))?;
    ensure!(ty.get("write").is_none(), "E_COMPONENT: protected {name}");
    let fields = ty["defaults"].as_object().unwrap();
    let input = value
        .as_object_mut()
        .context("E_COMPONENT: expected object")?;
    if name == "StateMachine" {
        match input.get("version").map(Value::as_u64) {
            Some(Some(0)) => {
                ensure!(
                    !input.contains_key("state"),
                    "E_COMPONENT_VERSION: ambiguous state"
                );
                let state = input
                    .remove("mode")
                    .context("E_COMPONENT_VERSION: missing mode")?;
                input.insert("state".into(), state);
                input.insert("version".into(), json!(1));
            }
            None | Some(Some(1)) => {}
            _ => anyhow::bail!("E_COMPONENT_VERSION: unsupported StateMachine"),
        }
    }
    ensure!(
        input.keys().all(|key| fields.contains_key(key)),
        "E_COMPONENT: unknown field in {name}"
    );
    for (key, default) in fields {
        let item = input.entry(key.clone()).or_insert_with(|| default.clone());
        let ok = match default {
            Value::String(_) => item.as_str().is_some_and(valid),
            Value::Null => item.is_null() || item.as_str().is_some_and(valid),
            Value::Bool(_) => item.is_boolean(),
            Value::Number(_) if name == "StateMachine" && key == "version" => item == 1,
            Value::Number(_) => {
                *item = number(item, &ty["ranges"][key])?;
                true
            }
            Value::Array(values) => {
                let arr = item
                    .as_array_mut()
                    .context("E_COMPONENT: expected vector")?;
                for x in &mut *arr {
                    *x = number(x, &ty["ranges"][key])?;
                }
                arr.len() == values.len()
            }
            _ => false,
        };
        ensure!(
            ok && ty["choices"][key]
                .as_array()
                .is_none_or(|v| v.contains(item)),
            "E_COMPONENT: invalid {name}.{key}"
        );
    }
    if name == "StateMachine" {
        for field in ["state", "pending", "listen"] {
            if let Some(value) = input[field].as_str() {
                ensure!(
                    value.len() <= 64
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                        && !matches!(value, "__proto__" | "prototype" | "constructor"),
                    "E_COMPONENT: invalid StateMachine.{field}"
                );
            }
        }
    }
    if name == "Passage" {
        ensure!(
            input["left_part"].is_null() == input["right_part"].is_null()
                && (input["left_part"].is_null() || input["left_part"] != input["right_part"]),
            "E_COMPONENT: expected two distinct passage sides"
        );
    }
    if name == "Camera" {
        ensure!(
            input["far_m"].as_f64() > input["near_m"].as_f64(),
            "E_COMPONENT: clipping planes"
        );
    }
    Ok(())
}
