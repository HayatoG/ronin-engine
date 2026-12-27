//! R13. Exercise both public transports using only child processes. Every
//! scenario has its own private copy of the reference project.
mod process;
use anyhow::{Context, Result, ensure};
use process::{Mcp, Rpc};
use serde_json::{Value, json};
use std::{env, path::Path, sync::Barrier, thread, time::Duration};

const TOOLS: [&str; 17] = [
    "ronin_capabilities",
    "ronin_help",
    "ronin_project",
    "ronin_check",
    "ronin_query",
    "ronin_plan",
    "ronin_apply",
    "ronin_forge",
    "ronin_session",
    "ronin_input",
    "ronin_step",
    "ronin_observe",
    "ronin_capture",
    "ronin_test",
    "ronin_profile",
    "ronin_build",
    "ronin_replay",
];

trait Client {
    fn call(&mut self, tool: &str, args: &Value) -> Result<Value>;
}

fn check(tool: &str, data: Value) -> Result<Value> {
    ensure!(
        data["ok"] == true && data["code"] == "OK",
        "E_AGENT: {tool}: {data}"
    );
    Ok(data)
}

fn request(client: &mut impl Client, tool: &str, args: Value) -> Result<Value> {
    let data = client.call(tool, &args)?;
    check(tool, data)
}

fn reject(
    client: &mut impl Client,
    tool: &str,
    args: Value,
    expected: Option<&str>,
) -> Result<Value> {
    let data = client.call(tool, &args)?;
    let code = data["code"]
        .as_str()
        .context("E_AGENT: missing error code")?;
    ensure!(
        data["ok"] == false && code.starts_with("E_") && expected.is_none_or(|c| c == code),
        "E_AGENT: {tool} expected {expected:?}, received {data}"
    );
    Ok(json!(code))
}

fn args(id: &str, mut body: Value) -> Value {
    body["request_id"] = json!(id);
    body["project_id"] = json!("courtyard");
    body
}

fn query(id: &str) -> Value {
    args(id, json!({"scene":"narrow_gate","entity":"gate_frame"}))
}

fn session(id: &str, session: &str, action: &str, rev: &Value) -> Value {
    let mut data = args(
        id,
        json!({"session_id":session,"action":action,"expected_revision":rev}),
    );
    if action == "open" {
        data["scene"] = json!("narrow_gate");
    }
    data
}

fn observe(id: &str, session: &str) -> Value {
    args(id, json!({"session_id":session}))
}

fn gate(client: &mut impl Client, id: &str) -> Result<Value> {
    let data = request(
        client,
        "ronin_forge",
        args(id, json!({"asset_id":"narrow"})),
    )?;
    ensure!(
        data["revision"].is_string() && data["result"]["asset_revision"].is_string(),
        "E_AGENT: missing authoring revisions"
    );
    Ok(data)
}

fn batch(id: &str, original: &Value, width: f64) -> Value {
    args(
        id,
        json!({"schema_version":1,"expected_revision":original["revision"],"operations":[
        {"op":"forge.set_parameter","asset_id":"narrow","expected_asset_revision":original["result"]["asset_revision"],
            "parameter":"clear_width_m","value":width},
        {"op":"asset.rebuild_and_bind","asset_id":"narrow","scope":"all_instances"}]}),
    )
}

fn diff(report: &Value) -> Result<Value> {
    let mut changes = report["changed"]
        .as_array()
        .context("E_R13: no diff")?
        .clone();
    ensure!(
        !changes.is_empty()
            && changes
                .iter()
                .all(|c| c["path"].is_string() && c["before"] != c["after"]),
        "E_R13: expected verified per-file changes"
    );
    changes.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(Value::Array(changes))
}

fn capture(client: &mut impl Client, root: &Path) -> Result<Value> {
    if env::var("RONIN_AGENT_GPU").as_deref() != Ok("1") {
        return Ok(Value::Null);
    }
    request(
        client,
        "ronin_capture",
        args(
            "proof",
            json!({
                "session_id":"playing","camera":"player","width":320,"height":180
            }),
        ),
    )?;
    let image = image::open(root.join(".ronin/runs/proof/frame.png"))?.to_rgba8();
    ensure!(
        image.dimensions() == (320, 180) && image.pixels().any(|p| p != image.get_pixel(0, 0)),
        "E_CAPTURE: invalid evidence"
    );
    Ok(json!({"width":320,"height":180,"pixels":blake3::hash(image.as_raw()).to_hex().as_str()}))
}

fn journey(client: &mut impl Client, root: &Path) -> Result<Value> {
    let capabilities = request(client, "ronin_capabilities", json!({}))?;
    for name in TOOLS {
        ensure!(
            capabilities["result"]["tools"]
                .as_array()
                .is_some_and(|items| items.iter().any(|v| v == name)),
            "E_AGENT: missing capability {name}"
        );
    }
    request(client, "ronin_help", json!({"name":"ronin_apply"}))?;
    request(client, "ronin_help", json!({"name":"batch"}))?;
    let project = request(client, "ronin_project", json!({"request_id":"project"}))?;
    ensure!(
        project["result"]["project_id"] == "courtyard",
        "E_PROJECT: wrong root"
    );
    request(client, "ronin_check", json!({"request_id":"check"}))?;
    request(
        client,
        "ronin_test",
        args("denied", json!({"scenario":"locked_gate","seed":48291})),
    )?;
    let profile = request(
        client,
        "ronin_profile",
        args("measure", json!({"scenario":"locked_gate","repetitions":2})),
    )?;
    ensure!(
        profile["revision"] == project["revision"]
            && profile["result"]["ticks_per_second"]
                .as_f64()
                .is_some_and(|rate| rate > 0.)
            && !profile["result"]["metrics"]["gpu_ms"].is_object(),
        "E_PROFILE: headless session"
    );
    reject(
        client,
        "ronin_profile",
        args(
            "measure-invalid",
            json!({"scenario":"locked_gate","repetitions":21}),
        ),
        Some("E_LIMIT"),
    )?;
    let gate_row = request(client, "ronin_query", query("before"))?;
    ensure!(
        gate_row["result"]["entity"]["asset"] == "narrow",
        "E_QUERY: incorrect gate asset"
    );
    let page = request(
        client,
        "ronin_query",
        args("page", json!({"scene":"narrow_gate","limit":1})),
    )?;
    ensure!(
        page["result"]["entities"]
            .as_object()
            .is_some_and(|e| e.len() == 1)
            && page["result"]["next_offset"] == 1,
        "E_QUERY: missing pagination"
    );
    let limit = reject(
        client,
        "ronin_query",
        args("limit", json!({"limit":101})),
        Some("E_LIMIT"),
    )?;
    let mut other = query("other-project");
    other["project_id"] = json!("elsewhere");
    let wrong_project = reject(client, "ronin_query", other, Some("E_PROJECT"))?;
    let escape = reject(
        client,
        "ronin_query",
        args("escape", json!({"scene":"../outside"})),
        None,
    )?;
    let original = gate(client, "inspect")?;
    let old = &original["revision"];
    let opened = request(
        client,
        "ronin_session",
        session("open", "playing", "open", old),
    )?;
    ensure!(
        opened["result"]["state"]["tick"] == 0,
        "E_SESSION: unexpected starting state"
    );
    let mut edit = batch("preview", &original, 0.9);
    edit["session_id"] = json!("playing");
    let plan = request(client, "ronin_plan", edit.clone())?;
    ensure!(&plan["revision"] == old, "E_PLAN: premature activation");
    let mut invalid = edit.clone();
    invalid["request_id"] = json!("invalid");
    invalid["operations"][1]["scope"] = json!("invalid");
    let bad_batch = reject(client, "ronin_apply", invalid, None)?;
    ensure!(
        &gate(client, "after-invalid")?["revision"] == old,
        "E_TRANSACTION: partial edit"
    );
    edit["request_id"] = json!("commit");
    let applied = request(client, "ronin_apply", edit.clone())?;
    let rev = &applied["revision"];
    let changes = diff(&applied)?;
    ensure!(
        rev.is_string() && rev != old && changes == diff(&plan)?,
        "E_R13: plan and apply diverged"
    );
    let duplicate = request(client, "ronin_apply", edit.clone())?;
    ensure!(
        &duplicate["revision"] == rev && diff(&duplicate)? == changes,
        "E_IDEMPOTENCY: duplicate edit"
    );
    let mut altered = edit.clone();
    altered["operations"][0]["value"] = json!(0.86);
    let reused = reject(client, "ronin_apply", altered, Some("E_IDEMPOTENCY"))?;
    edit["request_id"] = json!("stale");
    let stale = reject(client, "ronin_apply", edit, Some("E_REVISION_CONFLICT"))?;
    let updated = gate(client, "updated")?;
    ensure!(
        updated["result"]["asset_revision"] != original["result"]["asset_revision"]
            && &updated["revision"] == rev,
        "E_TRANSACTION: corrected asset missing"
    );

    request(
        client,
        "ronin_session",
        session("second", "isolated", "open", rev),
    )?;
    request(
        client,
        "ronin_input",
        args(
            "neutral",
            json!({"session_id":"isolated",
        "expected_revision":rev,"frames":[{"movement":[0,0],"look":[0,0],"held":[]}]}),
        ),
    )?;
    request(
        client,
        "ronin_step",
        args(
            "one",
            json!({"session_id":"isolated","expected_revision":rev,"ticks":1}),
        ),
    )?;
    let too_many = reject(
        client,
        "ronin_step",
        args(
            "too-many",
            json!({
        "session_id":"playing","expected_revision":rev,"ticks":1801}),
        ),
        Some("E_LIMIT"),
    )?;
    let input = args(
        "journey",
        json!({"session_id":"playing","expected_revision":rev,"scenario":"complete_run"}),
    );
    request(client, "ronin_input", input.clone())?;
    let repeated = request(client, "ronin_input", input)?;
    ensure!(
        repeated["result"]["queued"] == 360,
        "E_IDEMPOTENCY: duplicate input"
    );
    let step = args(
        "advance",
        json!({"session_id":"playing","expected_revision":rev,"ticks":360}),
    );
    let advanced = request(client, "ronin_step", step.clone())?;
    let state = &advanced["result"]["state"];
    ensure!(
        state["tick"] == 360
            && state["flags"]["victory"] == true
            && state["digest"].is_string()
            && state["clear_width_m"]
                .as_f64()
                .is_some_and(|w| (w - 0.9).abs() < 1e-5),
        "E_PLAY: the corrected gate still blocks the journey {state}"
    );
    ensure!(
        request(client, "ronin_step", step)?["result"]["state"] == *state,
        "E_IDEMPOTENCY: duplicate step"
    );
    let seen = request(client, "ronin_observe", observe("observe", "playing"))?;
    ensure!(
        seen["result"]["state"] == *state
            && seen["result"]["events"]
                .as_array()
                .is_some_and(|e| !e.is_empty()),
        "E_OBSERVE: lost session or events"
    );
    let tail = request(
        client,
        "ronin_observe",
        args(
            "after-events",
            json!({
        "session_id":"playing","cursor":seen["result"]["cursor"]}),
        ),
    )?;
    ensure!(
        tail["result"]["events"] == json!([]),
        "E_OBSERVE: replayed events"
    );
    let area = request(
        client,
        "ronin_observe",
        args(
            "region",
            json!({"session_id":"playing","region":[-1,-1,-7,1,2,-5],"limit":1,"camera":"free","eye":[0,1.6,-1.5],"target":[0,0.58,-6],"entity":"reward_chest"}),
        ),
    )?;
    ensure!(
        area["result"]["region"]["entities"][0]["id"] == "reward_chest"
            && area["result"]["view"]["target"]["status"] == "visible"
            && area["result"]["state"].get("flags").is_none()
            && serde_json::to_vec(&area)?.len() < 65536,
        "E_OBSERVE: bounded region and sightline {area}"
    );
    let other = request(client, "ronin_observe", observe("parallel", "isolated"))?;
    ensure!(
        other["result"]["state"]["tick"] == 1
            && other["result"]["state"]["flags"]["victory"] == false,
        "E_ISOLATION: shared mutable state"
    );
    let image = capture(client, root)?;
    for key in ["playing", "isolated"] {
        request(
            client,
            "ronin_session",
            session(&format!("close-{key}"), key, "close", rev),
        )?;
        reject(
            client,
            "ronin_observe",
            observe(&format!("gone-{key}"), key),
            Some("E_SESSION"),
        )?;
    }
    Ok(
        json!({"revision":rev,"asset":updated["result"]["asset_revision"],"changed":changes,
        "errors":[limit,wrong_project,escape,bad_batch,reused,stale,too_many],
        "state":state,"events":seen["result"]["events"],"capture":image}),
    )
}

fn read_only(client: &mut impl Client) -> Result<()> {
    let before = gate(client, "ro-inspect")?;
    request(client, "ronin_query", query("ro-query"))?;
    reject(
        client,
        "ronin_apply",
        batch("read-only", &before, 0.98),
        Some("E_CAPABILITY"),
    )?;
    ensure!(
        gate(client, "ro-after")?["revision"] == before["revision"],
        "E_CAPABILITY: unauthorized mutation"
    );
    Ok(())
}

fn simultaneous(cli: &mut Rpc<'_>) -> Result<Value> {
    let original = gate(cli, "race-inspect")?;
    let barrier = Barrier::new(3);
    let [left, right, read] = thread::scope(|scope| -> Result<_> {
        let handles = [
            ("ronin_apply", batch("left", &original, 0.9)),
            ("ronin_apply", batch("right", &original, 0.96)),
            ("ronin_query", query("reader")),
        ]
        .map(|(tool, body)| {
            let barrier = &barrier;
            let cli = &*cli;
            scope.spawn(move || {
                barrier.wait();
                cli.send(tool, &body)
            })
        });
        let [a, b, c] = handles;
        Ok([
            a.join().map_err(|_| anyhow::anyhow!("E_THREAD"))??,
            b.join().map_err(|_| anyhow::anyhow!("E_THREAD"))??,
            c.join().map_err(|_| anyhow::anyhow!("E_THREAD"))??,
        ])
    })?;
    let (winner, loser) = if left["ok"] == true {
        (&left, &right)
    } else {
        (&right, &left)
    };
    ensure!(
        winner["ok"] == true && loser["code"] == "E_REVISION_CONFLICT",
        "E_CONCURRENCY: expected exactly one writer {left} {right}"
    );
    ensure!(
        read["ok"] == true
            && read["result"]["entity"]["asset"] == "narrow"
            && (read["revision"] == original["revision"] || read["revision"] == winner["revision"]),
        "E_CONCURRENCY: read outside a committed revision {read}"
    );
    let current = gate(cli, "race-result")?;
    ensure!(
        current["revision"] == winner["revision"],
        "E_CONCURRENCY: wrong winner"
    );
    Ok(json!({"writers":2,"accepted":1,"conflict":loser["code"],"consistent_read":true}))
}

pub fn verify() -> Result<Value> {
    crate::cargo::run(&["build", "--locked", "--offline", "-p", "ronin-cli"])?;
    let bin = crate::desktop::binary("ronin").canonicalize()?;
    let tmp = tempfile::tempdir()?;
    let copy = |name: &str| -> Result<_> {
        let root = tmp.path().join(name);
        crate::desktop::copy_dir(Path::new("examples/courtyard"), &root)?;
        Ok(root.canonicalize()?)
    };
    let mcp_root = copy("mcp")?;
    let cli_root = copy("rpc")?;
    let race_root = copy("concurrent")?;
    let mut mcp = Mcp::open(&bin, &mcp_root, false, false)?;
    let names = mcp.names.clone();
    let first = journey(&mut mcp, &mcp_root).context("E_R13: MCP journey")?;
    mcp.cancel_and_probe(args("cancelled", json!({"scenario":"complete_run"})))?;
    mcp.close()?;
    let mut cli = Rpc::new(&bin, &cli_root, false);
    let second = journey(&mut cli, &cli_root).context("E_R13: CLI journey")?;
    ensure!(
        first == second,
        "E_R13: MCP and CLI differ\n{first}\n{second}"
    );
    let mut restricted = Mcp::open(&bin, &mcp_root, true, false)?;
    read_only(&mut restricted)?;
    restricted.close()?;
    let mut restricted = Rpc::new(&bin, &cli_root, true);
    read_only(&mut restricted)?;
    restricted.close()?;
    let rev = &second["revision"];
    request(
        &mut cli,
        "ronin_session",
        session("pre-crash", "volatile", "open", rev),
    )?;
    cli.reconnect()?;
    reject(
        &mut cli,
        "ronin_observe",
        observe("post-crash", "volatile"),
        Some("E_SESSION"),
    )?;
    ensure!(
        &gate(&mut cli, "durable")?["revision"] == rev,
        "E_RPC: lost project after restart"
    );
    cli.close()?;
    let mut ttl = Mcp::open(&bin, &mcp_root, false, true)?;
    request(
        &mut ttl,
        "ronin_session",
        session("open-ttl", "expiring", "open", rev),
    )?;
    request(&mut ttl, "ronin_observe", observe("live-ttl", "expiring"))?;
    thread::sleep(Duration::from_millis(1350));
    reject(
        &mut ttl,
        "ronin_observe",
        observe("dead-ttl", "expiring"),
        Some("E_SESSION"),
    )?;
    ensure!(
        &gate(&mut ttl, "after-ttl")?["revision"] == rev,
        "E_SESSION: persisted edit lost"
    );
    ttl.close()?;
    let mut rpc = Rpc::new(&bin, &race_root, false);
    let concurrency = simultaneous(&mut rpc)?;
    rpc.close()?;
    Ok(
        json!({"ok":true,"tools":names,"protocol":"2025-11-25","parity":first,"concurrency":concurrency,
        "cli_reconnected":true,"stale_session_rejected":true,"expired_session_rejected":true,
        "read_only":["mcp","rpc"],"cancellation_probe":true,
        "unverified":if second["capture"].is_null(){vec!["GPU capture (set RONIN_AGENT_GPU=1)"]}else{vec![]}}),
    )
}

/// Check MCP publication and idempotency using the actual optimized host
/// executable. The reference CLI builds into an independent destination.
pub fn package_proof(bin: &Path) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("shrine");
    crate::desktop::copy_dir(Path::new("examples/courtyard"), &root)?;
    let cli = bin.join("ronin");
    let mut mcp = Mcp::open(&cli, &root, false, false)?;
    let open = request(&mut mcp, "ronin_project", json!({"request_id":"open"}))?;
    let a = args("host", json!({"expected_revision":open["revision"]}));
    reject(
        &mut mcp,
        "ronin_build",
        args("old", json!({"expected_revision":"stale"})),
        Some("E_REVISION_CONFLICT"),
    )?;
    let first = request(&mut mcp, "ronin_build", a.clone())?;
    let cached = request(&mut mcp, "ronin_build", a.clone())?;
    ensure!(
        first == cached
            && first["result"]["metrics"]["omitted_assets"]
                .as_u64()
                .is_some_and(|n| n >= 2),
        "E_PACKAGE: session build receipt or dependency selection"
    );
    let mut other = a.clone();
    other["game_version"] = json!("1.1.1");
    reject(&mut mcp, "ronin_build", other, Some("E_IDEMPOTENCY"))?;
    mcp.close()?;
    let mut ro = Mcp::open(&cli, &root, true, false)?;
    reject(&mut ro, "ronin_build", a, Some("E_CAPABILITY"))?;
    ro.close()?;
    let out = std::process::Command::new(&cli)
        .current_dir(&root)
        .args([
            "build",
            "--release",
            "--target",
            "host",
            "--out",
            "dist/other",
            "--json",
        ])
        .output()?;
    let value: Value = serde_json::from_slice(&out.stdout)?;
    ensure!(
        out.status.success()
            && value["result"]["manifest_blake3"] == first["result"]["manifest_blake3"]
            && std::fs::read(root.join("dist/host/manifest.json"))?
                == std::fs::read(root.join("dist/other/manifest.json"))?,
        "E_PACKAGE: CLI/MCP builds diverged {value}"
    );
    let source = root.join("src/main.ts");
    std::fs::write(source, "const x: number = 'wrong';")?;
    let bad = std::process::Command::new(&cli)
        .current_dir(&root)
        .args(["build", "--release", "--out", "dist/bad", "--json"])
        .output()?;
    let failure: Value = serde_json::from_slice(&bad.stdout)?;
    ensure!(
        !bad.status.success()
            && failure["code"] == "E_TYPESCRIPT"
            && !root.join("dist/bad").try_exists()?,
        "E_PACKAGE: invalid source compiled {failure}"
    );
    ronin_project::distribution::verify(&root.join("dist/host"))?;
    Ok(
        json!({"ok":true,"identical":true,"cached":true,"stale_rejected":true,"read_only":true,"type_error":failure["code"],"build":first["result"]}),
    )
}
