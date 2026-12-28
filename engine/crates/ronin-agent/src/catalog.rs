//! Public names, field lists, schemas and help come from one registry.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

type Spec = (&'static str, &'static str, &'static str);
const PUBLIC: &[Spec] = &[
    (
        "ronin_capabilities",
        "List supported tools, quotas and versions.",
        "?request_id",
    ),
    (
        "ronin_help",
        "Get a tool or document schema by name.",
        "?request_id name",
    ),
    (
        "ronin_project",
        "Open the authorized root or create a new project in a fresh child folder.",
        "request_id ?project_id ?action ?name ?template",
    ),
    (
        "ronin_check",
        "Check authored data and prepared assets.",
        "request_id ?project_id",
    ),
    (
        "ronin_query",
        "Read a scene or entity. Filter by ID prefix or asset and paginate with offset, limit.",
        "request_id project_id ?scene ?entity ?prefix ?asset_id ?offset",
    ),
    (
        "ronin_plan",
        "Validate operations in a private revision. See ronin_help with name=batch.",
        "schema_version request_id project_id expected_revision ?session_id operations",
    ),
    (
        "ronin_apply",
        "Apply an atomic batch, or use action undo/redo with no operations.",
        "schema_version request_id project_id expected_revision ?session_id ?operations ?action",
    ),
    (
        "ronin_forge",
        "Inspect an asset. Set recipe=true to include the document. Use action=plan/apply for Forge batches.",
        "request_id project_id ?asset_id ?offset ?recipe ?action ?schema_version ?expected_revision ?operations ?session_id",
    ),
    (
        "ronin_session",
        "Open, pause, resume or close a world. Only explicit steps advance time.",
        "request_id project_id session_id expected_revision action ?scene ?seed",
    ),
    (
        "ronin_input",
        "Queue a scenario or an array of InputFrame objects.",
        "request_id project_id session_id expected_revision ?scenario ?frames",
    ),
    (
        "ronin_step",
        "Advance 1 to 1800 ticks. Missing input is neutral.",
        "request_id project_id session_id expected_revision ?ticks",
    ),
    (
        "ronin_observe",
        "Read state and events after cursor. Region uses [min XYZ, max XYZ] in metres and offset, limit. Camera adds geometry, gpu requests pixel counts.",
        "request_id project_id session_id ?cursor ?region ?offset ?camera ?eye ?target ?entity ?width ?height ?gpu",
    ),
    (
        "ronin_capture",
        "Save color, depth and object IDs in .ronin/runs/<request_id>.",
        "request_id project_id session_id ?camera ?eye ?target ?width ?height",
    ),
    (
        "ronin_replay",
        "Mark a live tick or export, seek, compare and inspect recordings under .ronin/runs.",
        "request_id project_id action ?session_id ?expected_revision ?label ?recording ?other ?tick ?before ?cross_revision",
    ),
    (
        "ronin_build",
        "Create a host release in dist/<request_id> with just the entry scene and its dependencies.",
        "request_id project_id expected_revision ?game_version",
    ),
    (
        "ronin_profile",
        "Profile one scenario without devices. Use the local CLI for native window profiles.",
        "request_id project_id scenario ?repetitions",
    ),
    (
        "ronin_test",
        "Execute a named input-only scenario and evaluate assertions.",
        "request_id project_id scenario ?seed",
    ),
];
fn spec(name: &str) -> Result<Spec> {
    PUBLIC
        .iter()
        .find(|s| s.0 == name)
        .copied()
        .context("E_USAGE: unknown tool")
}
fn field(key: &str) -> Value {
    match key {
        "schema_version" => json!({"type":"integer","const":1}),
        "repetitions" => json!({"type":"integer","minimum":1,"maximum":20}),
        "tick" | "before" | "ticks" | "seed" | "offset" | "cursor" | "limit" | "width"
        | "height" => {
            json!({"type":"integer","minimum":0})
        }
        "frames" | "operations" => json!({"type":"array","items":{"type":"object"}}),
        "eye" | "target" | "region" => {
            let n = if key == "region" { 6 } else { 3 };
            json!({"type":"array","minItems":n,"maxItems":n,"items":{"type":"number"}})
        }
        "recipe" | "gpu" | "cross_revision" => json!({"type":"boolean"}),
        _ => json!({"type":"string","minLength":1}),
    }
}
fn tool((name, desc, fields): Spec) -> Value {
    let mut properties = json!({"limit":field("limit")});
    let mut required = vec![];
    for token in fields.split_whitespace() {
        let key = token.trim_start_matches('?');
        properties[key] = field(key);
        if key == token {
            required.push(key);
        }
    }
    json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})
}
pub fn tools(read_only: bool) -> Vec<Value> {
    PUBLIC
        .iter()
        .copied()
        .filter(|s| !read_only || !matches!(s.0, "ronin_apply" | "ronin_capture" | "ronin_build"))
        .map(tool)
        .collect()
}
pub fn schema(name: &str) -> Result<Value> {
    if name == "sdk.v1" {
        return Ok(ronin_sdk::legacy_schema());
    }
    Ok(match name.strip_suffix(".v1").unwrap_or(name) {
        "distribution" => ronin_project::distribution::schema(),
        "job" => crate::jobs::schema(),
        "replay" => json!(schemars::schema_for!(ronin_replay::Replay)),
        "batch" => ronin_authoring::schema(),
        "input" => json!(schemars::schema_for!(ronin_core::InputFrame)),
        "scenario" => json!(schemars::schema_for!(ronin_testkit::Scenario)),
        "sdk" | "sdk.v2" => ronin_sdk::schema(),
        "tools" => {
            json!({"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","x-ronin-tools":tools(false)})
        }
        "scene" | "prefab" | "assets" | "project" => {
            ronin_project::schemas()
                .into_iter()
                .chain(ronin_scene::schemas())
                .find(|(s, _)| s.trim_end_matches(".v1") == name.trim_end_matches(".v1"))
                .context("E_SCHEMA: no document")?
                .1
        }
        key => tool(spec(key)?),
    })
}
pub fn capabilities(read_only: bool) -> Value {
    let mut v = crate::capabilities();
    v["tools"] = json!(
        tools(read_only)
            .into_iter()
            .map(|d| d["name"].clone())
            .collect::<Vec<_>>()
    );
    v["read_only"] = json!(read_only);
    v["sessions"] = json!({"max":8,"max_ticks_per_step":1800,"response_bytes":65536,"request_bytes":4194304,"idle_ms":crate::hub::ttl().as_millis(),"revision":"authored project"});
    v
}
pub(crate) fn validate(name: &str, args: &Value, read_only: bool) -> Result<()> {
    if read_only {
        ensure!(
            !matches!(name, "ronin_apply" | "ronin_capture" | "ronin_build")
                && !(name == "ronin_replay" && args["action"] == "export")
                && !(name == "ronin_forge" && args["action"] == "apply")
                && !(name == "ronin_project" && args["action"] == "create"),
            "E_CAPABILITY: read-only"
        );
    }
    let (_, _, fields) = spec(name)?;
    let tokens = fields.split_whitespace();
    for key in tokens.clone().filter(|k| !k.starts_with('?')) {
        ensure!(args.get(key).is_some(), "E_CONTRACT: missing {key}");
    }
    for (k, v) in args.as_object().context("E_CONTRACT: expected arguments")? {
        ensure!(
            k == "limit" || tokens.clone().any(|t| t.trim_start_matches('?') == k),
            "E_CONTRACT: unknown field {k}"
        );
        let ok = match field(k)["type"].as_str().unwrap() {
            "integer" => v.is_u64(),
            "boolean" => v.is_boolean(),
            "array" if matches!(k.as_str(), "eye" | "target" | "region") => {
                v.as_array().is_some_and(|row| {
                    row.len() == (if k == "region" { 6 } else { 3 })
                        && row
                            .iter()
                            .all(|v| v.as_f64().is_some_and(|x| (x as f32).is_finite()))
                })
            }
            "array" => v.is_array(),
            _ => v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 256),
        };
        ensure!(ok, "E_CONTRACT: wrong type or length for {k}");
    }
    for key in ["request_id", "session_id", "project_id"] {
        if let Some(id) = args[key].as_str() {
            ensure!(safe(id), "E_CONTRACT: invalid {key}");
        }
    }
    ensure!(
        (1..=100).contains(&args["limit"].as_u64().unwrap_or(20)),
        "E_LIMIT: limit 1..100"
    );
    Ok(())
}
pub fn safe(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
