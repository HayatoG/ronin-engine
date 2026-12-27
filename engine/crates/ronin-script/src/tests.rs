use super::*;
fn vm(body: &str) -> Result<Vm> {
    Vm::new(
        &format!("var Ronin=(()=>({{default(req){{{body}}}}}))()"),
        "",
    )
}
fn load_error(js: &str, map: &str) -> String {
    match Vm::new(js, map) {
        Ok(_) => panic!("unexpected successful load"),
        Err(e) => e.to_string(),
    }
}
fn fails(body: &str, expected: &str) -> Result<()> {
    let msg = vm(body)?.call(&json!({})).unwrap_err().to_string();
    assert!(msg.starts_with(expected), "{body}: {msg}");
    Ok(())
}

#[test]
fn synchronous_esbuild_export_and_serialized_tick_rng() {
    let mut vm = Vm::new(
        r#""use strict";
var Ronin = (() => {
  var out = {};
  Object.defineProperty(out, "default", {get: () => handler, enumerable:true});
  function handler(ctx) { return {commands:[{tick:ctx.tick,rng:ctx.rng,tag:ctx.tag}]}; }
  return out;
})();"#,
        "",
    )
    .unwrap();
    let request = json!({"tick":17,"rng":0.25,"tag":"chave 🔑"});
    for _ in 0..12 {
        assert_eq!(vm.call(&request).unwrap(), json!({"commands":[request]}));
    }
    let stats = vm.metrics();
    assert_eq!(stats["calls"], 12);
    assert_eq!(stats["reloads"], 0);
    assert_eq!(stats["commands"], 12);
    assert_eq!(
        stats["request_bytes"],
        serde_json::to_vec(&request).unwrap().len() * 12
    );
    assert!(stats["response_bytes"].as_u64().unwrap() > 0);
}

#[test]
fn source_map_points_to_typescript_for_load_and_invocation() -> Result<()> {
    let map = r#"{"version":3,"sources":["../src/shrine.ts"],"names":[],"mappings":";AAME"}"#;
    let mut script = Vm::new(
        "var Ronin={default(){\nthrow new Error('missing key');\n}};",
        map,
    )?;
    let message = script.call(&json!({})).unwrap_err().to_string();
    assert!(
        message.contains("src/shrine.ts:7:3") && message.contains("missing key"),
        "{message}"
    );
    let message = load_error("var Ronin={};\nthrow new Error('boot');", map);
    assert!(
        message.contains("src/shrine.ts:7:3") && message.contains("boot"),
        "{message}"
    );
    assert!(load_error("0", "invalid").contains("E_SCRIPT_SOURCE_MAP"));
    assert!(load_error("const Ronin = {}", "").contains("E_SCRIPT_EXPORT"));
    Ok(())
}

#[test]
fn no_ambient_authority_or_background_tasks() -> Result<()> {
    let mut script = vm(
        r#"return {commands:[typeof Date,typeof performance,typeof Math.random,typeof process,
       typeof fetch,typeof require,typeof Deno,typeof WebAssembly,typeof Function,typeof eval,
       typeof (()=>{}).constructor,typeof globalThis.console,typeof globalThis.std,typeof Atomics]};"#,
    )?;
    let report = script.call(&json!({}))?;
    assert_eq!(report["commands"], json!(vec!["undefined"; 14]));
    assert!(load_error("import x from 'unavailable';", "").contains("E_SCRIPT_RUNTIME"));
    assert!(
        load_error("import('unavailable'); var Ronin={default(){}}", "").contains("E_SCRIPT_ASYNC")
    );
    fails(
        "import('unavailable'); return {commands:[]};",
        "E_SCRIPT_ASYNC",
    )?;
    fails("return (async()=>({commands:[]}))();", "E_SCRIPT_ASYNC")?;
    fails("return require('unavailable');", "E_SCRIPT_RUNTIME")?;
    Ok(())
}

#[test]
fn interrupt_load_and_call_then_discard_tainted_realm() -> Result<()> {
    let start = Instant::now();
    assert!(load_error("for(;;){}", "").contains("E_SCRIPT_TIMEOUT"));
    let mut script = vm(
        "if(req.fail){globalThis.poisoned=true;while(true){}} return {commands:[!!globalThis.poisoned]};",
    )?;
    assert!(
        script
            .call(&json!({"fail":true}))
            .unwrap_err()
            .to_string()
            .contains("E_SCRIPT_TIMEOUT")
    );
    assert_eq!(script.call(&json!({}))?, json!({"commands":[false]}));
    assert_eq!(script.metrics()["reloads"], 1);
    assert!(start.elapsed() < Duration::from_secs(3));
    Ok(())
}

#[test]
fn budgets_apply_to_heap_stack_and_transport() -> Result<()> {
    assert!(load_error(&" ".repeat(BUNDLE_BYTES + 1), "").contains("E_SCRIPT_LIMIT"));
    assert!(load_error("0", &" ".repeat(MAP_BYTES + 1)).contains("E_SCRIPT_LIMIT"));
    fails(
        "new Uint8Array(16000000);return {commands:[]};",
        "E_SCRIPT_MEMORY",
    )?;
    fails("function f(){return 1+f();}f();", "E_SCRIPT_STACK")?;
    fails(
        "return {commands:new Array(129).fill({})};",
        "E_SCRIPT_LIMIT",
    )?;
    fails(
        "return {commands:[],nested:Array(1025).fill(1)};",
        "E_SCRIPT_LIMIT",
    )?;
    fails("return {commands:['á'.repeat(34000)]};", "E_SCRIPT_LIMIT")?;
    fails(
        "const a={};a.child=a;return {commands:[a]};",
        "E_SCRIPT_LIMIT",
    )?;
    let mut boundary =
        vm("let child=0; for(let i=0;i<23;i++)child=[child]; return {commands:[],child};")?;
    assert!(boundary.call(&json!({}))?["child"].is_array());
    fails(
        "let child=0; for(let i=0;i<24;i++)child=[child]; return {commands:[],child};",
        "E_SCRIPT_LIMIT",
    )?;
    let mut script = vm("return {commands:[]}")?;
    for request in [
        json!(vec![0; QUEUE + 1]),
        json!("x".repeat(INPUT + 1)),
        json!("\n".repeat(INPUT / 2)),
    ] {
        assert!(
            script
                .call(&request)
                .unwrap_err()
                .to_string()
                .contains("E_SCRIPT_LIMIT")
        );
    }
    let mut deep = json!(0);
    for _ in 0..=DEPTH {
        deep = Value::Array(vec![deep]);
    }
    assert!(
        script
            .call(&deep)
            .unwrap_err()
            .to_string()
            .contains("E_SCRIPT_LIMIT")
    );
    assert_eq!(script.call(&json!({}))?, json!({"commands":[]}));
    Ok(())
}

#[test]
fn reject_non_json_partial_commands_and_serializer_callbacks() -> Result<()> {
    for body in [
        "return {commands:[{ok:true},NaN]};",
        "return {commands:[Infinity]};",
        "return {commands:[undefined]};",
        "return {commands:[()=>1]};",
        "return undefined;",
        "return {commands:[new Map()]};",
        "return {commands:1};",
        "return {get commands(){while(true){}}};",
        "return {commands:[{get value(){while(true){}}}]};",
        "return {commands:[],toJSON(){while(true){}}};",
    ] {
        fails(body, "E_SCRIPT_RESPONSE")?;
    }
    Ok(())
}

#[test]
fn budgets_cover_startup_and_error_formatting_without_partial_effects() -> Result<()> {
    let message = load_error("new Uint8Array(16000000); var Ronin={default(){}}", "");
    assert!(message.starts_with("E_SCRIPT_MEMORY"), "{message}");
    let mut script = vm(r#"
        if (req.fail) {
            globalThis.tainted = 1;
            const e = new Error("failure");
            Object.defineProperty(e, "message", {get() { for(;;){} }});
            throw e;
        }
        return {commands:[{clean:!globalThis.tainted}]};
    "#)?;
    let error = script.call(&json!({"fail":true})).unwrap_err();
    assert!(error.to_string().starts_with("E_SCRIPT_TIMEOUT"), "{error}");
    assert_eq!(script.metrics()["commands"], 0);
    assert_eq!(
        script.call(&json!({}))?,
        json!({"commands":[{"clean":true}]})
    );
    Ok(())
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn scheduled_wait_and_runaway_script_have_separate_limits() {
    let mut deadline = Deadline::new(CALL);
    std::thread::sleep(CALL + Duration::from_millis(5));
    assert!(!deadline.expired());
    deadline.wall = Instant::now();
    assert!(deadline.expired());
}

#[test]
fn stack_budget_starts_at_vm_entry_even_with_deep_host_frames() -> Result<()> {
    #[inline(never)]
    fn nested(vm: &mut Vm) -> Result<Value> {
        let host_frame = [0_u8; STACK + 64 * 1024];
        let response = vm.call(&json!({"tick": 17}));
        std::hint::black_box(&host_frame);
        response
    }
    let mut game = vm("return {commands:[{tick:req.tick}]};")?;
    assert_eq!(nested(&mut game)?["commands"][0]["tick"], 17);
    let mut bad = vm("function recurse(){return 1+recurse();}recurse();")?;
    let error = nested(&mut bad).unwrap_err().to_string();
    assert!(error.starts_with("E_SCRIPT_STACK"), "{error}");
    assert_eq!(game.metrics()["limits"]["stack_bytes"], 256 * 1024);
    Ok(())
}
