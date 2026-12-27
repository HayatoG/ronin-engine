use crate::{catalog, paths};
use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use ronin_forge as forge;
use serde_json::{Value, json};
use std::{path::Path, time::Instant};

fn arguments(tool: &str, args: &Value) -> Result<()> {
    let spec = catalog::tools()
        .into_iter()
        .find(|t| t["name"] == tool)
        .context("E_CONTRACT: unknown tool")?;
    let schema = &spec["inputSchema"];
    for key in schema["required"]
        .as_array()
        .context("E_INTERNAL: input schema")?
    {
        let field = key.as_str().context("E_INTERNAL: required key")?;
        ensure!(args.get(field).is_some(), "E_CONTRACT: missing {field}");
    }
    for (field, value) in args
        .as_object()
        .context("E_CONTRACT: arguments must be an object")?
    {
        let ty = &schema["properties"][field];
        let ok = match ty["type"].as_str() {
            Some("array") => value
                .as_array()
                .is_some_and(|v| !v.is_empty() && v.len() <= 4 && v.iter().all(Value::is_string)),
            Some("integer") => value.as_u64().is_some_and(|n| {
                n >= ty["minimum"].as_u64().unwrap_or(0)
                    && n <= ty["maximum"].as_u64().unwrap_or(u64::MAX)
            }),
            Some("string") => {
                value.is_string()
                    && ty["enum"]
                        .as_array()
                        .is_none_or(|options| options.contains(value))
            }
            Some("boolean") => value.is_boolean(),
            Some("object") => value.is_object(),
            _ => false,
        };
        ensure!(ok, "E_CONTRACT: unknown or invalid argument {field}");
    }
    Ok(())
}

fn execute(root: &Path, tool: &str, mut args: Value) -> Result<Value> {
    arguments(tool, &args)?;
    let path =
        |field: &str| paths::resolve(root, args[field].as_str().context("E_CONTRACT: path")?);
    match tool {
        "forge_capabilities" => {
            let mut out = forge::capabilities();
            out["limits"]["response_bytes"] = json!(crate::MAX_REPLY);
            out["limits"]["request_bytes"] = json!(crate::MAX_INPUT);
            out["limits"]["job_seconds"] = json!(crate::SECONDS);
            Ok(out)
        }
        "forge_bake" => forge::bake::publish(
            &path("input")?,
            &forge::bake::BakeProfile::named(args["profile"].as_str().context("E_PROFILE: name")?)?,
            &path("out")?,
        ),
        "forge_edit_region" => {
            let (input, out) = (path("input")?, path("out")?);
            forge::edit_region(&input, args["edit"].take(), &out)
        }
        "forge_inspect" => {
            let input = path("input")?;
            args.as_object_mut()
                .context("E_CONTRACT: arguments")?
                .remove("input");
            let options = serde_json::from_value(args).context("E_CONTRACT: invalid query")?;
            forge::inspect_page(forge::inspect(&input)?, &options)
        }
        "forge_import" => forge::import(&path("input")?, &path("out")?),
        "forge_plan" | "forge_apply" => forge::agent_edit(
            &path("project")?,
            args["batch"].take(),
            tool == "forge_apply",
        ),
        "forge_create" => {
            let out = path("out")?;
            forge::create_recipe(args["recipe"].take(), &out)
        }
        "forge_build" => forge::model::build(&path("input")?, &path("out")?),
        "forge_select" => {
            let recipe = forge::model::recipe(&path("input")?)?;
            let selection = serde_json::from_value(args["selection"].take())
                .context("E_CONTRACT: invalid selection")?;
            forge::model::select(
                &recipe,
                args["part"].as_str().context("E_CONTRACT: part")?,
                &selection,
            )
        }
        "forge_export" => forge::export(
            &path("project")?,
            args["policy"].as_str().context("E_CONTRACT: policy")?,
            &path("out")?,
        ),
        "forge_verify" => {
            let before = path("before")?;
            let after = path("after")?;
            let batch =
                serde_json::from_value(args["batch"].take()).context("E_CONTRACT: invalid edit")?;
            forge::verify(&before, &after, &batch)
        }
        "forge_preview" => {
            let input = path("input")?;
            let out = path("out")?;
            let size = args["size"].as_u64().unwrap_or(512) as u32;
            let views: Vec<String> = match args.get("views") {
                None => ["front", "side", "top", "iso"].map(str::to_owned).into(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            paths::preview_files(&out, &views)?;
            forge::preview::preview(&input, &out, &views, "cpu", size, 0., None)
        }
        _ => bail!("E_CONTRACT: unknown tool"),
    }
}

fn thumbnail(root: &Path, report: &Value) -> Result<Value> {
    let name = report["artifacts"][0]
        .as_str()
        .context("E_IMAGE: no view")?;
    let source = paths::resolve(root, name)?;
    let pixels = image::load_from_memory_with_format(
        &forge::read_limited(&source)?,
        image::ImageFormat::Png,
    )?;
    let mut encoded = std::io::Cursor::new(Vec::new());
    pixels
        .thumbnail(80, 80)
        .write_to(&mut encoded, image::ImageFormat::Png)?;
    ensure!(encoded.get_ref().len() <= 32 * 1024, "E_LIMIT: thumbnail");
    Ok(
        json!({"type":"image","mimeType":"image/png","data":base64::engine::general_purpose::STANDARD.encode(encoded.get_ref())}),
    )
}

fn reply(value: Value, error: bool) -> Value {
    let text = value.to_string();
    let text = if text.len() <= 16_384 {
        text
    } else {
        json!({"ok":!error,"page":value["page"],"revision":value["revision"],"details":"structuredContent"}).to_string()
    };
    json!({"isError":error,"structuredContent":value,"content":[{"type":"text","text":text}]})
}

pub fn failure(code: &str, message: &str) -> Value {
    let detail = message.chars().take(1024).collect::<String>();
    reply(
        json!({"schema_version":1,"ok":false,"code":code,"revision_before":null,"revision":null,"changed":[],"artifacts":[],"preserved":[],"losses":[],"unverified":[],"metrics":{},"diagnostics":[{"code":code,"message":detail}]}),
        true,
    )
}

pub fn call(root: &Path, params: &Value) -> Result<Value> {
    let start = Instant::now();
    let name = params["name"]
        .as_str()
        .context("E_CONTRACT: missing tool name")?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let image = name == "forge_preview" && args["thumbnail"] == true;
    let mut data = execute(root, name, args)?;
    if let Some(paths) = data.get_mut("artifacts").and_then(Value::as_array_mut) {
        for value in paths {
            if let Some(name) = value
                .as_str()
                .and_then(|p| Path::new(p).strip_prefix(root).ok())
            {
                *value = json!(name.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    data["schema_version"] = json!(1);
    data["metrics"]["elapsed_us"] = json!(start.elapsed().as_micros());
    data["ok"] = json!(true);
    let mut result = reply(forge::envelope(data)?, false);
    if image {
        let img = thumbnail(root, &result["structuredContent"])?;
        result["content"]
            .as_array_mut()
            .context("E_INTERNAL: content")?
            .push(img);
    }
    Ok(result)
}
