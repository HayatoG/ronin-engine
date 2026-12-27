use crate::creation::ronin;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn build() -> Result<()> {
    crate::cargo::run(&["build", "--offline", "--locked", "-p", "ronin-cli"])?;
    Ok(())
}
pub fn jobs() -> Result<Value> {
    build()?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    crate::desktop::copy_dir(Path::new("examples/courtyard"), root)?;
    let job = ronin(
        root,
        &[
            "job",
            "create",
            "--scenario",
            "locked_gate",
            "--seed",
            "48123",
            "--out",
            "job.json",
        ],
    )?;
    let report = ronin(
        root,
        &["job", "run", "--job", "job.json", "--out", "result"],
    )?;
    ensure!(
        job["result"]["job"]["seed"] == 48123
            && report["result"]["ok"] == true
            && root.join("result/receipt.json").is_file(),
        "E_JOB_PROOF"
    );
    let mut proof = ronin(root, &["job", "verify"])?["result"].take();
    ensure!(
        proof["equivalent"] == true
            && proof["outcomes"]["cancelled"] == "E_CANCELLED"
            && proof["outcomes"]["timeout"] == "E_TIMEOUT"
            && proof["outcomes"]["failed"] == "E_ASSERTION",
        "E_JOB_PROOF: incomplete results"
    );
    let source = root
        .join(proof["out"].as_str().context("E_JOB_PROOF: path")?)
        .canonicalize()?;
    ensure!(
        source.starts_with(root.canonicalize()?) && source.is_dir(),
        "E_JOB_PROOF: escaped work folder"
    );
    let out = if std::env::var("RONIN_SAVE_EVIDENCE").as_deref() == Ok("1") {
        Path::new("../.ronin/evidence/E15/workers")
    } else {
        Path::new("target/job-smoke")
    };
    let dest = tempfile::Builder::new().prefix("r18-").tempdir_in({
        fs::create_dir_all(out)?;
        out
    })?;
    for path in proof["artifacts"]
        .as_array()
        .context("E_JOB_PROOF: artifacts")?
    {
        let file = path.as_str().context("E_JOB_PROOF: artifact name")?;
        let src = source.join(file).canonicalize()?;
        ensure!(
            src.starts_with(&source) && src.is_file(),
            "E_PATH: artifact"
        );
        let dst = dest.path().join(src.strip_prefix(&source)?);
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::copy(src, dst)?;
    }
    proof["out"] = json!(out.join(dest.path().file_name().unwrap()));
    let _ = dest.keep();
    Ok(proof)
}
pub fn verify() -> Result<Value> {
    build()?;
    let root = Path::new("examples/courtyard");
    let mut stats = json!({});
    let mut last = None;
    for name in ["empty", "complete_run", "chests_256", "hot_swap"] {
        let result = ronin(
            root,
            &[
                "profile",
                "--scenario",
                name,
                "--mode",
                "headless",
                "--quick",
            ],
        )?;
        let data = &result["result"];
        let metrics = &data["metrics"];
        ensure!(
            data["bottleneck"]["system"].is_string()
                && data["ticks_per_second"].as_f64().is_some_and(|s| s > 0.)
                && metrics["tick_ms"]["samples"] == data["ticks"]
                && metrics.get("gpu_ms").is_none()
                && data["sustained"] == false,
            "E_PROFILE: incomplete {name}"
        );
        if let Some(prior) = last.as_ref() {
            ensure!(
                ronin_agent::profile::compare(prior, data).is_err(),
                "E_PROFILE: accepted different workloads"
            );
        }
        if name == "complete_run" {
            for stage in ["js_ms", "physics_ms", "digest_ms", "animation_ms"] {
                ensure!(
                    metrics[stage]["max"].as_f64().is_some_and(|x| x > 0.),
                    "E_PROFILE: {stage}"
                );
            }
        }
        if name == "hot_swap" {
            ensure!(
                metrics["asset_edit_ms"]["max"]
                    .as_f64()
                    .is_some_and(|x| x > 0.),
                "E_PROFILE: no edits"
            );
        }
        let mut regressed = data.clone();
        regressed["metrics"]["tick_ms"]["p95"] =
            json!(2. * metrics["tick_ms"]["p95"].as_f64().unwrap());
        let change = ronin_agent::profile::compare(data, &regressed)?;
        ensure!(
            change["investigate"]
                .as_array()
                .is_some_and(|v| v.contains(&json!("tick_ms"))),
            "E_PROFILE: missed known regression"
        );
        stats[name] = json!({"bottleneck":data["bottleneck"],"ticks":data["ticks"],"digest":data["last_digest"]});
        last = Some(data.clone());
    }
    let transform = if std::env::var("RONIN_PROFILE_GPU").as_deref() == Ok("1") {
        transform(root)?
    } else {
        Value::Null
    };
    Ok(
        json!({"ok":true,"smoke":stats,"agent":requests(root)?,"transform":transform,
            "measurement_build": if cfg!(debug_assertions) {"debug"} else {"release"},
            "cli_smoke_build":"debug"}),
    )
}

/// Move a single rigid instance in a 256-object world. Require both shared
/// CPU handles and zero new device geometry or texture allocations.
fn transform(root: &Path) -> Result<Value> {
    use glam::Vec3;
    use ronin_render::{Camera, Extractor, Renderer};
    let mut bench = ronin_agent::profile::Bench::new(root, "chests_256")?;
    let game = &mut bench.game;
    let camera = Camera::look(Vec3::new(0., 22., 16.), Vec3::ZERO, 16. / 9., false)?;
    let mut extractor = Extractor::default();
    let mut gpu = Renderer::offscreen()?;
    let first = extractor.extract(game, camera)?;
    gpu.draw(&first, 640, 360)?;
    let old = gpu.capture(&first)?.finish(&gpu.device)?;
    let base = gpu.metrics();
    let builds = extractor.geometry_builds();
    let id = ronin_core::EntityId::from("case_136");
    let mut t = game.world().transform(&id)?;
    let mut samples = ronin_agent::profile::Samples::default();
    for i in 1..=20 {
        t.translation[1] = i as f32 * 0.1;
        let start = std::time::Instant::now();
        game.sim.step_with(&Default::default(), |phase, c| {
            if phase == ronin_sim::Phase::Commit {
                c.queue(ronin_world::Command::SetTransform(id.clone(), t))?;
            }
            Ok(())
        })?;
        let frame = extractor.extract(game, camera)?;
        samples.push(&json!({"step_and_extract_ms":ronin_agent::profile::ms(start)}));
        ensure!(
            game.world().transform(&id)?.translation == t.translation
                && frame.batches.len() == first.batches.len()
                && frame
                    .batches
                    .iter()
                    .zip(&first.batches)
                    .all(|(a, b)| std::sync::Arc::ptr_eq(&a.geometry, &b.geometry)),
            "E_TRANSFORM: geometry cache miss"
        );
        gpu.draw(&frame, 640, 360)?;
        if i == 20 {
            let new = gpu.capture(&frame)?.finish(&gpu.device)?;
            ensure!(
                new.ids != old.ids && new.color != old.color,
                "E_TRANSFORM: motion not visible"
            );
        }
    }
    let end = gpu.metrics();
    for key in [
        "buffer_allocations",
        "texture_allocations",
        "texture_decodes",
    ] {
        ensure!(end[key] == base[key], "E_TRANSFORM: unexpected {key}");
    }
    ensure!(
        builds > 0 && extractor.geometry_builds() == builds,
        "E_TRANSFORM: rebuilt meshes"
    );
    Ok(
        json!({"changes":20,"entity":id,"builds_at_start":builds,"new_geometry":extractor.geometry_builds()-builds,"texture_decodes":end["texture_decodes"].as_u64().unwrap()-base["texture_decodes"].as_u64().unwrap(),"before":base,"after":end,"timings":samples.summary()}),
    )
}
fn requests(root: &Path) -> Result<Value> {
    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::Instant,
    };
    let client = ronin_agent::hub::Hub::new(root, true, |_, _, _| {
        anyhow::bail!("E_NO_RENDER_ADAPTER: CPU test")
    })?;
    let cancel = Arc::new(AtomicBool::new(false));
    let mut samples = ronin_agent::profile::Samples::default();
    let mut pages = 0;
    for i in 0..21 {
        let mut args = json!({"request_id":format!("sample-{i}"),"project_id":"courtyard","scene":"courtyard"});
        if i % 2 == 0 {
            args["entity"] = json!("reward_chest");
        } else {
            args["limit"] = json!(3);
        }
        let start = Instant::now();
        let (status, report) = client.call("ronin_query", args, cancel.clone());
        let latency = ronin_agent::profile::ms(start);
        let bytes = serde_json::to_vec(&report)?.len();
        ensure!(status == 0 && bytes <= 65536, "E_AGENT: query");
        if i > 0 {
            pages += usize::from(report["result"]["next_offset"].is_number());
            samples.push(&json!({"latency_ms":latency,"bytes":bytes}));
        }
    }
    ensure!(pages == 10, "E_PAGE: {pages}");
    let (status,reply)=client.call("ronin_profile",json!({"request_id":"profile","project_id":"courtyard","scenario":"complete_run","repetitions":2}),cancel);
    ensure!(
        status == 0 && reply["result"]["ticks"] == 720 && reply["result"]["mode"] == "headless",
        "E_PROFILE: agent {reply}"
    );
    Ok(
        json!({"transport":"local session mailbox","calls":20,"paginated":pages,"paginated_fraction":0.5,"summary":samples.summary()}),
    )
}
