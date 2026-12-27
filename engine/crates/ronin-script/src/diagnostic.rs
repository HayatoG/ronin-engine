use anyhow::{Context, Result, ensure};
use rquickjs::{Ctx, Error};
use serde_json::Value;
use sourcemap::SourceMap;

pub const BUNDLE: &str = "ronin.bundle.js";

pub fn parse_map(raw: &str) -> Result<Option<SourceMap>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let json: Value = serde_json::from_str(raw).context("E_SCRIPT_SOURCE_MAP: malformed JSON")?;
    ensure!(
        json["version"] == 3
            && json["mappings"].is_string()
            && json["sources"].is_array()
            && json.get("sections").is_none(),
        "E_SCRIPT_SOURCE_MAP: expected a flat v3 source map"
    );
    let roots = json["sources"].as_array().unwrap().len();
    ensure!(
        roots <= 4096
            && roots * json["sourceRoot"].as_str().map_or(0, str::len) <= super::MAP_BYTES,
        "E_SCRIPT_LIMIT: source paths"
    );
    SourceMap::from_slice(raw.as_bytes())
        .context("E_SCRIPT_SOURCE_MAP: invalid mappings")
        .map(Some)
}

fn location(stack: &str, map: Option<&SourceMap>) -> Option<String> {
    let (_, loc) = stack.split_once(&format!("{BUNDLE}:"))?;
    let mut parts = loc.split(|c: char| !c.is_ascii_digit());
    let line = parts.next()?.parse::<u32>().ok()?;
    let col = parts
        .next()
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(1);
    if let Some(token) = map?.lookup_token(line.saturating_sub(1), col.saturating_sub(1))
        && token.get_dst_line() == line.saturating_sub(1)
        && let Some(file) = token.get_source()
    {
        let path = file.replace('\\', "/");
        let name = if path.starts_with('/') || path.contains(':') {
            path.rsplit('/').next().unwrap_or("script.ts")
        } else {
            path.trim_start_matches("../")
        };
        return Some(format!(
            "{}:{}:{}",
            clean(name),
            token.get_src_line().saturating_add(1),
            token.get_src_col().saturating_add(1)
        ));
    }
    None
}

fn clean(input: &str) -> String {
    input
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}

pub fn js_error(ctx: &Ctx<'_>, err: Error, map: Option<&SourceMap>) -> anyhow::Error {
    // Extract diagnostics while the interrupt handler and heap limit are still
    // active. An Error can itself have user-provided getters.
    if matches!(err, Error::Allocation) {
        return anyhow::anyhow!("E_SCRIPT_MEMORY: QuickJS allocation");
    }
    let (message, stack) = if err.is_exception() {
        let value = ctx.catch();
        if let Some(ex) = value.as_exception() {
            let msg = ex
                .message()
                .unwrap_or_else(|| "JavaScript exception".into());
            let stack = ex.stack().unwrap_or_default();
            (msg, stack)
        } else {
            (
                value
                    .as_string()
                    .and_then(|s| s.to_string().ok())
                    .unwrap_or_else(|| "JavaScript exception".into()),
                String::new(),
            )
        }
    } else {
        (err.to_string(), String::new())
    };
    let message = clean(&message);
    let code = if message.contains("out of memory") || message.contains("allocation failed") {
        "E_SCRIPT_MEMORY"
    } else if message.contains("stack overflow") || message.contains("stack size") {
        "E_SCRIPT_STACK"
    } else if message.starts_with("E_SCRIPT_") {
        ""
    } else {
        "E_SCRIPT_RUNTIME"
    };
    let at = location(&stack, map)
        .or_else(|| {
            let (_, loc) = stack.split_once(&format!("{BUNDLE}:"))?;
            Some(format!(
                "{BUNDLE}:{}",
                loc.chars()
                    .take_while(|c| c.is_ascii_digit() || *c == ':')
                    .take(24)
                    .collect::<String>()
            ))
        })
        .map_or_else(String::new, |s| format!(" at {s}"));
    let prefix = if code.is_empty() {
        String::new()
    } else {
        format!("{code}: ")
    };
    anyhow::anyhow!("{prefix}{message}{at}")
}
