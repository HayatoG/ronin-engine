use anyhow::{Context, Result, ensure};
use ronin_assets::{
    AssetId, AssetSource, EntityId, Placement, Placements, PreparedAsset, runtime::RuntimeSource,
};
use ronin_forge_bridge::{pair, source::chest};
use serde_json::{Value, json};
use std::{hint::black_box, process::Command, sync::Arc, time::Instant};

fn tree() -> Result<Vec<String>> {
    let out = Command::new("cargo")
        .args([
            "tree",
            "--locked",
            "--offline",
            "--no-default-features",
            "-p",
            "ronin-assets",
            "-e",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()?;
    ensure!(
        out.status.success(),
        "E_TREE: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut names = String::from_utf8(out.stdout)?
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    for p in &names {
        ensure!(
            !(p.starts_with("ronin-")
                && !matches!(
                    p.as_str(),
                    "ronin-asset" | "ronin-asset-io" | "ronin-assets" | "ronin-core"
                ))
                && !matches!(p.as_str(), "rmcp" | "wgpu" | "winit"),
            "E_PROFILE: {p} in runtime"
        );
    }
    ensure!(
        names.iter().any(|n| n == "ronin-asset-io"),
        "E_PROFILE: reader missing"
    );
    Ok(names)
}

fn width(asset: &PreparedAsset) -> Result<f32> {
    let i = asset.bindings.get("base").context("base")?;
    let b = asset.bundle.node_bounds()?[*i].context("base bounds")?;
    Ok(b.max[0] - b.min[0])
}

pub fn verify() -> Result<Value> {
    let logical = AssetId::from("chest_oak");
    let (glb, manifest) = pair("chest")?;
    let old = RuntimeSource {
        glb: &glb,
        manifest: &manifest,
    }
    .prepare(logical.clone())?;
    let mut source = chest()?;
    ensure!(
        source.prepare(logical.clone())?.revision == old.revision,
        "E_SOURCE"
    );
    let mut scene = Placements::default();
    let a = EntityId::from("a");
    let b = EntityId::from("b");
    let one = Placement {
        translation: [2., 0., 1.],
        clip: "open".into(),
        phase: 0.6,
        anchors: vec!["hinge_left".into(), "lid".into()],
        overrides: [("lid".into(), [1., 0., 0., 1.])].into(),
        flags: [("looted".to_owned(), true)].into(),
    };
    let two = Placement {
        translation: [-3., 0., -5.],
        phase: 0.,
        flags: Default::default(),
        ..one.clone()
    };
    let original = scene.add(a.clone(), old.clone(), one.clone())?;
    ensure!(
        original == scene.add(b.clone(), old.clone(), two.clone())?,
        "E_DEDUP"
    );
    let retained = scene.frame(&a)?;
    let start = Instant::now();
    let key = logical.clone();
    let (mut source, asset) = std::thread::spawn(move || -> Result<_> {
        source.set("width_m", 1.6)?;
        let p = source.prepare(key)?;
        Ok((source, p))
    })
    .join()
    .map_err(|_| anyhow::anyhow!("E_PREPARE: worker failed"))??;
    let time = start.elapsed().as_micros();
    let plan = scene.stage(asset)?;
    ensure!(
        scene.registry().handle(&a)? == original,
        "E_EARLY_ACTIVATION"
    );
    let diff = scene.commit_at_tick(plan, 120)?;
    let now = scene.registry().handle(&a)?;
    ensure!(
        now != original
            && now == scene.registry().handle(&b)?
            && scene.registry().get(original).is_err(),
        "E_GENERATION"
    );
    ensure!(scene.get(&a)? == &one && scene.get(&b)? == &two, "E_STATE");
    let fa = scene.frame(&a)?;
    let fb = scene.frame(&b)?;
    ensure!(
        Arc::ptr_eq(&fa.asset.bundle, &fb.asset.bundle)
            && Arc::ptr_eq(&fa.asset.cpu, &fb.asset.cpu),
        "E_DUPLICATED"
    );
    let lid = fa.asset.bindings["lid"];
    ensure!(
        fa.matrices[lid].y_axis != fb.matrices[lid].y_axis
            && fa.matrices[lid].w_axis != fb.matrices[lid].w_axis,
        "E_POSE"
    );
    let w0 = width(&retained.asset)?;
    let w1 = width(&fa.asset)?;
    ensure!(
        (w0 - 1.2).abs() < 1e-5 && (w1 - 1.6).abs() < 1e-5,
        "E_WIDTH"
    );
    source.remove("hinge_left")?;
    let error = scene
        .stage(source.prepare(logical.clone())?)
        .err()
        .context("E_ACCEPTED_DANGLING")?;
    ensure!(
        error.to_string().contains("E_PART_IN_USE"),
        "wrong rejection {error}"
    );
    let wrong = pair("door")?.1;
    ensure!(
        RuntimeSource {
            glb: &glb,
            manifest: &wrong
        }
        .prepare(logical)
        .is_err(),
        "E_MANIFEST"
    );
    ensure!(
        scene.registry().handle(&a)? == now
            && scene.registry().handle(&b)? == now
            && Arc::ptr_eq(&scene.frame(&a)?.asset.bundle, &fa.asset.bundle),
        "E_ROLLBACK"
    );
    let count = ronin_assets::preparations();
    let mut samples = Vec::new();
    for n in 0..=30 {
        let begin = Instant::now();
        for i in 0..10_000 {
            scene.translate(black_box(&a), black_box([i as f32 * 0.001, 0., 0.]))?;
        }
        if n != 0 {
            samples.push(begin.elapsed().as_nanos() as f64 / 10_000.);
        }
    }
    samples.sort_by(f64::total_cmp);
    let new_preparations = ronin_assets::preparations() - count;
    ensure!(new_preparations == 0, "E_RELOAD");
    let after = scene.frame(&a)?;
    ensure!(
        Arc::ptr_eq(&fa.asset.bundle, &after.asset.bundle)
            && Arc::ptr_eq(&fa.asset.cpu, &after.asset.cpu),
        "E_RELOAD"
    );
    scene.remove(&b)?;
    ensure!(scene.registry().get(now).is_ok(), "E_RELEASE");
    scene.remove(&a)?;
    ensure!(
        scene.registry().get(now).is_err() && (width(&fa.asset)? - w1).abs() < 1e-5,
        "E_RETAIN"
    );
    Ok(
        json!({"ok":true,"diff":diff,"width_m":[w0,w1],"preserved":[one,two],"rollback":error.to_string(),"swapped_manifest_rejected":true,"worker_us":time,"translation":{"profile":if cfg!(debug_assertions){"dev"}else{"release"},"new_preparations":new_preparations,"runs":30,"changes_per_run":10000,"p50_ns":samples[15],"p95_ns":samples[28],"same_cpu_buffers":true,"same_bundle":true},"runtime":tree()?}),
    )
}

#[test]
fn two_chests_keep_state() -> Result<()> {
    verify()?;
    Ok(())
}
