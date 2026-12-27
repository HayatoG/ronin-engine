//! T11 drives the public process interfaces from two isolated copies.
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

const BIN: &str = env!("CARGO_BIN_EXE_ronin-forge");
const PROJECT: &str = "chest.forge.json";
const VERSION: &str = "2025-11-25";

struct Mcp {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    id: u32,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        self.input.take();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Mcp {
    fn connect(root: &Path) -> Result<Self> {
        let mut child = Command::new(BIN)
            .args(["mcp", "--stdio", "--root"])
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            input,
            output,
            id: 0,
        };
        let init = client.rpc(
            "initialize",
            json!({"protocolVersion":VERSION,"capabilities":{},
            "clientInfo":{"name":"ronin-conformance","version":"1.0"}}),
        )?;
        assert_eq!(init["protocolVersion"], VERSION);
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let list = client.rpc("tools/list", json!({}))?;
        let tools = list["tools"].as_array().unwrap();
        for tool in [
            "forge_create",
            "forge_inspect",
            "forge_plan",
            "forge_apply",
            "forge_preview",
            "forge_export",
        ] {
            assert!(
                tools
                    .iter()
                    .any(|v| v["name"] == tool && v["inputSchema"].is_object()),
                "{tool}"
            );
        }
        Ok(client)
    }
    fn send(&mut self, msg: Value) -> Result<()> {
        let pipe = self.input.as_mut().unwrap();
        writeln!(pipe, "{msg}")?;
        pipe.flush()?;
        Ok(())
    }
    fn rpc(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params,"id":self.id}))?;
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line)? > 0,
            "EOF while waiting for {method}"
        );
        let response: Value =
            serde_json::from_str(&line).with_context(|| format!("non-protocol output: {line}"))?;
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], self.id);
        assert!(response["error"].is_null(), "{response}");
        Ok(response["result"].clone())
    }
    fn tool(&mut self, name: &str, args: Value, error: bool) -> Result<Value> {
        let result = self.rpc("tools/call", json!({"name":name,"arguments":args}))?;
        assert_eq!(
            result["isError"].as_bool().unwrap_or(false),
            error,
            "{name}: {result}"
        );
        assert_eq!(
            result["structuredContent"]["ok"], !error,
            "{name}: {result}"
        );
        Ok(result["structuredContent"].clone())
    }
}

fn cli(root: &Path, args: &[&str]) -> Result<Value> {
    let output = Command::new(BIN)
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()?;
    let response: Value = serde_json::from_slice(&output.stdout)?;
    assert!(
        output.status.success() && response["ok"] == true,
        "{args:?}: {response}"
    );
    Ok(response)
}

#[test]
fn t11_cli_and_mcp_make_the_same_edit_and_export() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("Raiz MCP");
    let other = temp.path().join("CLI");
    fs::create_dir(&root)?;
    fs::create_dir(&other)?;
    let mut client = Mcp::connect(&root)?;
    let recipe: Value =
        serde_json::from_str(include_str!("../../../examples/chest/chest.forge.json"))?;
    client.tool(
        "forge_create",
        json!({"recipe":recipe,"out":PROJECT}),
        false,
    )?;
    let file = root.join(PROJECT);
    let original = fs::read(&file)?;
    fs::write(other.join(PROJECT), &original)?;
    let inspected = client.tool("forge_inspect", json!({"input":PROJECT}), false)?;
    let revision = inspected["revision"].as_str().context("missing revision")?;
    let batch = json!({"schema_version":1,"expected_revision":revision,"policy":"strict",
        "operations":[{"op":"recipe.set_parameter","parameter":"lid_thickness_m","value":0.14}]});
    fs::write(other.join("edit.json"), serde_json::to_vec(&batch)?)?;
    let args = json!({"project":PROJECT,"batch":batch});
    let plan = client.tool("forge_plan", args.clone(), false)?;
    assert_eq!(fs::read(&file)?, original);
    let applied = client.tool("forge_apply", args.clone(), false)?;
    let standalone = cli(&other, &["apply", PROJECT, "--batch", "edit.json"])?;
    assert_eq!(applied["changed"], plan["changed"]);
    assert_eq!(applied["changed"], standalone["changed"]);
    assert_eq!(applied["revision"], standalone["revision"]);
    assert_ne!(applied["revision"], revision);
    let edited = fs::read(&file)?;
    let document: ronin_forge::model::Recipe = serde_json::from_slice(&edited)?;
    let mut expected: ronin_forge::model::Recipe = serde_json::from_slice(&original)?;
    expected.parameters.insert("lid_thickness_m".into(), 0.14);
    assert_eq!(document.parameters, expected.parameters);
    assert_eq!(document.materials, expected.materials);
    assert_eq!(document.evaluate()?, expected.evaluate()?);

    let conflict = client.tool("forge_apply", args, true)?;
    assert!(
        conflict.to_string().contains("E_REVISION_CONFLICT"),
        "{conflict}"
    );
    client.tool(
        "forge_export",
        json!({"project":PROJECT,"policy":"strict","out":"../escape.glb"}),
        true,
    )?;
    assert!(!temp.path().join("escape.glb").try_exists()?);
    assert_eq!(fs::read(file)?, edited);
    client.tool(
        "forge_export",
        json!({"project":PROJECT,"policy":"strict","out":"chest.glb"}),
        false,
    )?;
    cli(
        &other,
        &[
            "export",
            PROJECT,
            "--policy",
            "strict",
            "--out",
            "chest.glb",
        ],
    )?;
    let glb = fs::read(root.join("chest.glb"))?;
    assert_eq!(glb, fs::read(other.join("chest.glb"))?);
    ronin_forge::SourceAsset::parse(glb)?;
    client.tool(
        "forge_preview",
        json!({"input":"chest.glb","out":"views","size":256,
        "views":["front","side","top","iso"]}),
        false,
    )?;
    for name in ["front", "side", "top", "iso", "sheet"] {
        assert!(
            fs::read(root.join(format!("views/{name}.png")))?.starts_with(b"\x89PNG\r\n\x1a\n")
        );
    }
    client.input.take();
    assert!(client.child.wait()?.success());
    let mut tail = String::new();
    assert_eq!(
        client.output.read_line(&mut tail)?,
        0,
        "unexpected stdout: {tail}"
    );
    Ok(())
}
