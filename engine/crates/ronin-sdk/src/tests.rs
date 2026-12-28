use super::*;
use anyhow::{Context, Result, ensure};
use std::{
    env,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

#[test]
fn closed_discriminated_messages_and_types() {
    let schema = schema();
    let defs = &schema["$defs"];
    assert_eq!(defs["Commands"]["maxItems"], 128);
    assert_eq!(defs["Interactions"]["maxItems"], 1024);
    assert_eq!(defs["Entity"]["properties"]["position"], reference("Vec3"));
    assert_eq!(
        defs["Request"]["required"],
        json!([
            "sdk_major",
            "resources",
            "phase",
            "tick",
            "seed",
            "actor",
            "actions",
            "entities",
            "interactions",
            "events",
            "flags",
            "inventory",
            "state"
        ])
    );
    assert_eq!(
        defs["Request"]["properties"]["event_records"],
        reference("EventRecords")
    );
    assert_eq!(
        defs["Interaction"]["properties"]["action"],
        reference("OptionalId")
    );
    assert_eq!(
        defs["GameEvent"]["required"],
        json!(["name", "source", "target", "data"])
    );
    let ops = [
        "flag",
        "item",
        "emit",
        "emit_from",
        "play",
        "hide",
        "set",
        "objective",
        "sound",
        "spawn",
        "remove",
        "transition",
    ];
    let variants = defs["Command"]["oneOf"].as_array().unwrap();
    assert_eq!(variants.len(), ops.len());
    for (command, op) in variants.iter().zip(ops) {
        assert_eq!(command["properties"]["op"]["const"], op);
        assert!(DECLARATIONS.contains(&format!(r#"readonly op: "{op}""#)));
    }
    for record in variants
        .iter()
        .chain(["Request", "Entity", "Actions", "Interaction", "Response"].map(|k| &defs[k]))
    {
        assert_eq!(record["additionalProperties"], false);
        let fields = record["properties"].as_object().unwrap();
        let required = record["required"].as_array().unwrap();
        for key in required {
            assert!(fields.contains_key(key.as_str().unwrap()));
        }
        if record["properties"]["op"].is_object() {
            assert_eq!(required.len(), fields.len());
        }
    }
    let public_types = DECLARATIONS
        .split_once("export declare const defineGame")
        .unwrap()
        .0;
    assert!(SDK.starts_with(public_types));
}

#[test]
fn no_dangling_schema_references() {
    fn check(document: &Value, node: &Value) {
        if let Some(reference) = node["$ref"].as_str() {
            assert!(
                document
                    .pointer(reference.strip_prefix('#').unwrap())
                    .is_some(),
                "{reference}"
            );
        }
        match node {
            Value::Object(m) => m.values().for_each(|v| check(document, v)),
            Value::Array(a) => a.iter().for_each(|v| check(document, v)),
            _ => {}
        }
    }
    let document = schema();
    check(&document, &document);
}

// Keep the normal Rust suite independent of authoring packages. Exercise the
// actual tsc/esbuild distribution, with only our embedded test sources.
#[test]
#[ignore = "requires npm ci --ignore-scripts in engine/tools/ts"]
fn strict_compile_and_gameplay() -> Result<()> {
    let root = env::var_os("RONIN_TS_TOOLS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/ts"));
    let tools = root
        .canonicalize()
        .context("missing local TypeScript tools")?;
    let mut child = Command::new("node")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/src/contract.mjs"))
        .arg(tools)
        .env_remove("NODE_PATH")
        .env_remove("NODE_OPTIONS")
        .env_remove("ESBUILD_BINARY_PATH")
        .stdin(Stdio::piped())
        .spawn()?;
    let src = json!({"sdk":SDK,"example":EXAMPLE,"courtyard":COURTYARD,"declarations":DECLARATIONS,"guide":GUIDE});
    let result = child
        .stdin
        .take()
        .unwrap()
        .write_all(src.to_string().as_bytes());
    ensure!(
        child.wait()?.success(),
        "SDK TypeScript contract test failed"
    );
    Ok(result?)
}
