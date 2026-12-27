use super::*;

// A component in a variant may supply only one field. Required values are
// validated against the combined component after all layers have been merged.
fn component_schema() -> Value {
    let mut types = json!({});
    for (component, spec) in registry().as_object().unwrap() {
        let mut props = json!({});
        for (field, default) in spec["defaults"].as_object().unwrap() {
            let mut ty = match default {
                Value::Bool(_) => json!({"type":"boolean"}),
                Value::Number(_) => json!({"type":"number"}),
                Value::String(_) => json!({"type":"string","minLength":1}),
                Value::Null => json!({"type":["string","null"],"minLength":1}),
                Value::Array(items) => {
                    json!({"type":"array","minItems":items.len(),"maxItems":items.len(),"items":{"type":"number"}})
                }
                _ => unreachable!(),
            };
            if let Some(range) = spec["ranges"][field].as_array() {
                let n = if default.is_array() {
                    &mut ty["items"]
                } else {
                    &mut ty
                };
                n["minimum"] = range[0].clone();
                n["maximum"] = range[1].clone();
            }
            if let Some(opts) = spec["choices"].get(field) {
                ty["enum"] = opts.clone();
            }
            props[field] = ty;
        }
        types[component] = json!({"type":"object","properties":props,"additionalProperties":false});
    }
    json!({"type":"object","properties":types,"additionalProperties":false,"default":{}})
}

pub fn schemas() -> BTreeMap<String, Value> {
    let mut result = BTreeMap::new();
    for (name, mut schema) in [
        ("scene.v1", schemars::schema_for!(Scene).to_value()),
        ("prefab.v1", schemars::schema_for!(Prefab).to_value()),
    ] {
        let fields = component_schema();
        schema["$defs"]["Entity"]["properties"]["components"] = fields.clone();
        if name == "prefab.v1" {
            schema["properties"]["components"] = fields;
        }
        result.insert(name.to_owned(), schema);
    }
    result
}
