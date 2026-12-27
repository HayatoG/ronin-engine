use super::*;
use std::fs;
use tempfile::tempdir;

fn init(version: &str) -> Vec<Value> {
    vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":version,"clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    ]
}

fn call(id: i32, name: &str, args: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})
}

fn run(root: &Path, requests: Vec<Value>) -> Result<BTreeMap<i64, Value>> {
    let mut text = Vec::new();
    for request in requests {
        writeln!(text, "{request}")?
    }
    let mut out = Vec::new();
    transport(root, text.as_slice(), &mut out)?;
    let mut replies = BTreeMap::new();
    for line in out.lines() {
        let line = line?;
        assert!(line.len() < MAX_REPLY);
        let message: Value = serde_json::from_str(&line)?;
        let id = message["id"].as_i64().unwrap();
        assert!(replies.insert(id, message["result"].clone()).is_none());
    }
    Ok(replies)
}

#[test]
fn negotiates_protocol_embeds_resources_and_recovers_after_errors() -> Result<()> {
    let tmp = tempdir()?;
    let mut req = init("2025-03-26");
    req.push(json!({"jsonrpc":"2.0","method":"resources/list","id":1}));
    req.push(json!({"jsonrpc":"2.0","method":"resources/read","id":2,"params":{"uri":"ronin://schemas/recipe-edit.v1.json"}}));
    req.push(call(3, "forge_inspect", json!({"input":"../bad.glb"})));
    req.push(call(4, "forge_capabilities", json!({"arbitrary":true})));
    req.push(call(5, "forge_capabilities", json!({})));
    let r = run(tmp.path(), req)?;
    assert_eq!(r[&0]["protocolVersion"], "2025-03-26");
    assert_eq!(
        r[&1]["resources"].as_array().unwrap().len(),
        catalog::RESOURCES.len()
    );
    let schema: Value = serde_json::from_str(r[&2]["contents"][0]["text"].as_str().unwrap())?;
    assert_eq!(schema["type"], "object");
    assert_eq!(r[&3]["structuredContent"]["code"], "E_PERMISSION");
    assert_eq!(r[&4]["structuredContent"]["code"], "E_CONTRACT");
    assert_eq!(r[&5]["structuredContent"]["ok"], true);
    assert_eq!(
        run(tmp.path(), init("unknown"))?[&0]["protocolVersion"],
        VERSIONS[0]
    );
    Ok(())
}

#[test]
fn excess_input_does_not_desynchronize_transport() -> Result<()> {
    let tmp = tempdir()?;
    let mut input = vec![b'x'; MAX_INPUT + 500];
    input.extend(b"\n{malformed}\n{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n");
    let mut output = Vec::new();
    transport(tmp.path(), input.as_slice(), &mut output)?;
    let records: Vec<Value> = serde_json::Deserializer::from_slice(&output)
        .into_iter()
        .collect::<serde_json::Result<_>>()?;
    assert_eq!(records.len(), 3);
    assert_eq!(records[0]["error"]["code"], -32600);
    assert_eq!(records[1]["error"]["code"], -32700);
    assert_eq!(records[2]["id"], 9);
    let output = Mutex::new(Vec::new());
    send(&output, success(&json!(1), json!("x".repeat(MAX_REPLY))))?;
    let bytes = output.into_inner().unwrap();
    assert!(bytes.len() <= MAX_REPLY);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes)?["result"]["structuredContent"]["code"],
        "E_LIMIT"
    );
    Ok(())
}

#[test]
fn inline_thumbnail_and_bounded_query_use_relative_paths() -> Result<()> {
    let tmp = tempdir()?;
    fs::write(
        tmp.path().join("hero.glb"),
        &ronin_fixtures::generate()?["hero.glb"],
    )?;
    let mut requests = init(VERSIONS[0]);
    requests.push(call(
        1,
        "forge_inspect",
        json!({"input":"hero.glb","limit":1}),
    ));
    requests.push(call(
        2,
        "forge_preview",
        json!({"input":"hero.glb","out":"art","size":64,"views":["front"],"thumbnail":true}),
    ));
    let r = run(tmp.path(), requests)?;
    assert_eq!(r[&1]["structuredContent"]["page"]["next"], 1);
    assert_eq!(r[&2]["structuredContent"]["artifacts"][0], "art/front.png");
    assert_eq!(r[&2]["content"][1]["mimeType"], "image/png");
    assert!(
        r[&2]["content"][1]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBOR")
    );
    Ok(())
}

#[test]
fn pending_cancellation_and_deadline_do_not_publish() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let project = root.join("source.forge.json");
    fs::write(
        root.join("hero.glb"),
        &ronin_fixtures::generate()?["hero.glb"],
    )?;
    let imported = ronin_forge::import(&root.join("hero.glb"), &project)?;
    let before = fs::read(&project)?;
    let lock = fs::File::create(root.join(".forge/write.lock"))?;
    lock.lock()?;
    let mut requests = init(VERSIONS[0]);
    requests.push(call(1,"forge_apply",json!({"project":"source.forge.json","batch":{
        "schema_version":1,"policy":"strict","expected_revision":imported["revision"],
        "operations":[{"op":"node.scale_local","target":"Helmet","factor":[1.15,1.15,1.15],"pivot":"local_origin","scope":"instance"}]
    }})));
    requests
        .push(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}));
    requests.push(json!({"jsonrpc":"2.0","method":"ping","id":2}));
    let replies = run(root, requests)?;
    assert!(!replies.contains_key(&1));
    assert_eq!(replies[&2], json!({}));
    assert_eq!(fs::read(&project)?, before);
    drop(lock);
    let (tx, rx) = mpsc::sync_channel(1);
    tx.send(Job{id:json!(3),params:json!({"name":"forge_import","arguments":{"input":"hero.glb","out":"expired.forge.json"}}),cancel:Arc::new(AtomicBool::new(false)),deadline:Instant::now()})?;
    drop(tx);
    let output = Mutex::new(Vec::new());
    work(root, rx, &Mutex::new(BTreeMap::new()), &output)?;
    let response: Value = serde_json::from_slice(&output.into_inner().unwrap())?;
    assert_eq!(response["result"]["structuredContent"]["code"], "E_LIMIT");
    assert!(!root.join("expired.forge.json").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlinks_are_denied_in_inputs_outputs_cache_and_preview_files() -> Result<()> {
    use std::os::unix::fs::symlink;
    let tmp = tempdir()?;
    let outside = tempdir()?;
    let root = tmp.path();
    symlink(outside.path(), root.join("escape"))?;
    assert!(paths::resolve(root, "escape/test.forge.json").is_err());
    fs::create_dir_all(root.join(".forge/cache"))?;
    symlink(
        outside.path().join("secret"),
        root.join(".forge/cache/data.mesh"),
    )?;
    assert!(paths::resolve(root, "project.forge.json").is_err());
    fs::create_dir(root.join("views"))?;
    symlink(
        outside.path().join("image"),
        root.join("views/front-depth.png"),
    )?;
    assert!(paths::preview_files(&root.join("views"), &["front".into()]).is_err());
    assert_eq!(fs::read_dir(outside.path())?.count(), 0);
    Ok(())
}

#[test]
fn bake_is_published_only_as_a_complete_directory() -> Result<()> {
    let tmp = tempdir()?;
    let chest = include_bytes!("../../../examples/chest/chest.forge.json");
    fs::write(tmp.path().join("chest.forge.json"), chest)?;
    let mut req = init(VERSIONS[0]);
    for (id, out) in [(1, "game"), (2, "game"), (3, "../outside")] {
        req.push(call(
            id,
            "forge_bake",
            json!({"input":"chest.forge.json","profile":"game-static","out":out}),
        ));
    }
    let r = run(tmp.path(), req)?;
    let result = &r[&1]["structuredContent"];
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["metrics"]["clips"], 1);
    assert_eq!(r[&2]["isError"], true);
    assert_eq!(r[&3]["structuredContent"]["code"], "E_PERMISSION");
    for name in ["model.glb", "model.ronin.json", "report.json"] {
        assert!(tmp.path().join("game").join(name).is_file())
    }
    assert_eq!(fs::read(tmp.path().join("chest.forge.json"))?, chest);
    Ok(())
}
