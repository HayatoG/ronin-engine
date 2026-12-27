//! Independent evidence for authorized local scale edits.
use crate::{
    ForgeDocument, Scales, SourceAsset,
    edit::{EditBatch, scales},
    read_limited,
};
use anyhow::{Context, Result, ensure};
use ronin_verify::{pose, sample_times};
use serde_json::{Value, json};
use std::path::Path;

const ABS: f64 = 1e-5;
const REL: f64 = 1e-5;

fn close(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= ABS + REL * a.abs().max(b.abs())
}

pub fn strict(before: &SourceAsset, after: &[u8], allowed: &Scales) -> Result<Value> {
    let structure = crate::preservation::compare(before.bytes(), after, allowed)
        .map_err(|e| anyhow::anyhow!("E_PRESERVATION: {e:#}"))?;
    let source = before.json();
    let bin = ronin_gltf::split(before.bytes())?.bin;
    let (result, raw) = ronin_gltf::borrowed(after)?;
    let clips = source["animations"].as_array().map_or(0, Vec::len);
    let mut counts = 0;
    let mut samples = vec![];
    let mut vertex_checks = 0usize;
    let mut max_error = 0f64;
    let mut uniform = Scales::new();
    for (&idx, target) in allowed {
        let original: [f32; 3] = source["nodes"][idx]
            .get("scale")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?
            .unwrap_or([1.; 3]);
        let ratio: [f32; 3] = std::array::from_fn(|k| target[k] / original[k]);
        if ratio.iter().all(|r| (*r - ratio[0]).abs() < 1e-6) {
            uniform.insert(idx, ratio);
        }
    }
    for clip in (0..clips).map(Some).chain((clips == 0).then_some(None)) {
        let times = match clip {
            Some(i) => sample_times(source, bin, i)?,
            None => vec![0.],
        };
        ensure!(
            !times.is_empty() && times.len() <= 4096 - counts,
            "E_LIMIT: animation samples"
        );
        for t in times {
            crate::check_cancel()?;
            let a = pose(source, bin, clip, t).context("E_PRESERVATION: source pose")?;
            let b = pose(&result, raw.bin, clip, t).context("E_PRESERVATION: output pose")?;
            ensure!(
                a.vertices.len() == b.vertices.len() && a.pivots.len() == b.pivots.len(),
                "E_PRESERVATION: node count"
            );
            let mut targets = vec![];
            for (i, (old, new)) in a.vertices.iter().zip(&b.vertices).enumerate() {
                let pivot = a.pivots[i];
                for (x, y) in pivot.iter().zip(b.pivots[i]) {
                    ensure!(
                        (*x - y).abs() <= ABS as f32,
                        "E_PRESERVATION: /nodes/{i}/pivot at {t}"
                    );
                }
                ensure!(old.len() == new.len(), "E_PRESERVATION: vertex count");
                if allowed.contains_key(&i) {
                    if targets.len() < 8 {
                        targets.push(json!({"node":i,"pivot":pivot,"first_vertex":new.first()}));
                    }
                    if !uniform.contains_key(&i) {
                        continue;
                    }
                }
                let factor = uniform.get(&i).map_or(1., |s| s[0]) as f64;
                for (j, (p, q)) in old.iter().zip(new).enumerate() {
                    for k in 0..3 {
                        let expected = pivot[k] as f64 + (p[k] as f64 - pivot[k] as f64) * factor;
                        let found = q[k] as f64;
                        ensure!(
                            close(expected, found),
                            "E_PRESERVATION: /nodes/{i}/vertices/{j}/{k} at {t}"
                        );
                        max_error = max_error.max((expected - found).abs());
                    }
                    vertex_checks += 1;
                }
            }
            if samples.len() < 12 {
                samples.push(json!({"clip":clip,"seconds":t,"targets":targets}));
            }
            counts += 1;
        }
    }
    let mut unverified = vec!["Khronos (external)", "between samples"];
    if uniform.len() != allowed.len() {
        unverified.push("nonuniform target vertex distances");
    }
    let paths: Vec<_> = allowed
        .keys()
        .map(|i| format!("/nodes/{i}/scale"))
        .collect();
    Ok(
        json!({"policy":"strict","changed":paths,"preserved":["BIN","unlisted JSON","sampled protected vertices","pivots"],
        "structure":structure,"samples":samples,"tolerances":{"position_m":ABS,"relative_scale":REL,"angle_rad":1e-4},
        "metrics":{"sample_count":counts,"vertex_checks":vertex_checks,"max_component_error_m":max_error,"output_bytes":after.len()},
        "source_hash":before.hash(),"hash":crate::hash(after),"losses":[],"unverified":unverified,"diagnostics":[],"artifacts":[]}),
    )
}

pub fn verify(input: &Path, out: &Path, batch: &EditBatch) -> Result<Value> {
    let src = SourceAsset::open(input)?;
    let mut doc = ForgeDocument::new(src.hash(), src.json())?;
    batch.validate(&doc.revision)?;
    let allowed = scales(&src, &batch.operations)?;
    let mut report = strict(&src, &read_limited(out)?, &allowed)?;
    report["revision_before"] = json!(doc.revision);
    doc.undo.push(vec![]);
    doc.operations = batch
        .operations
        .iter()
        .map(serde_json::to_value)
        .collect::<serde_json::Result<_>>()?;
    doc.advance_revision()?;
    report["revision"] = json!(doc.revision);
    Ok(report)
}

#[test]
fn tolerance_boundary() {
    assert!(close(0., 0.99999e-5));
    assert!(!close(0., 1.0001e-5));
    assert!(!close(1., f64::NAN));
}
