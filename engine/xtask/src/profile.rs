use crate::creation::ronin;
use anyhow::{Context,Result,ensure};
use serde_json::{Value,json};
use std::{fs,path::Path};

fn build()->Result<()>{
    crate::cargo::run(&["build","--offline","--locked","-p","ronin-cli"])?;
    Ok(())
}
pub fn jobs()->Result<Value>{
    build()?;
    let tmp=tempfile::tempdir()?;
    let root=tmp.path();
    crate::desktop::copy_dir(Path::new("examples/courtyard"),root)?;
    let job=ronin(root,&["job","create","--scenario","locked_gate","--seed","48123","--out","job.json"])?;
    let report=ronin(root,&["job","run","--job","job.json","--out","result"])?;
    ensure!(job["result"]["job"]["seed"]==48123 && report["result"]["ok"]==true && root.join("result/receipt.json").is_file(),"E_JOB_PROOF");
    let mut proof=ronin(root,&["job","verify"])?["result"].take();
    ensure!(proof["equivalent"]==true&&proof["outcomes"]["cancelled"]=="E_CANCELLED"&& proof["outcomes"]["timeout"]=="E_TIMEOUT" && proof["outcomes"]["failed"]=="E_ASSERTION","E_JOB_PROOF: incomplete results");
    let source=root.join(proof["out"].as_str().context("E_JOB_PROOF: path")?).canonicalize()?;
    ensure!(source.starts_with(root.canonicalize()?) && source.is_dir(),"E_JOB_PROOF: escaped work folder");
    let out=if std::env::var("RONIN_SAVE_EVIDENCE").as_deref()==Ok("1"){
        Path::new("../.ronin/evidence/E15/workers")
    }else{Path::new("target/job-smoke")};
    let dest=tempfile::Builder::new().prefix("r18-").tempdir_in({fs::create_dir_all(out)?;out})?;
    for path in proof["artifacts"].as_array().context("E_JOB_PROOF: artifacts")?{
        let file=path.as_str().context("E_JOB_PROOF: artifact name")?;
        let src=source.join(file).canonicalize()?;
        ensure!(src.starts_with(&source)&&src.is_file(),"E_PATH: artifact");
        let dst=dest.path().join(src.strip_prefix(&source)?);
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::copy(src,dst)?;
    }
    proof["out"]=json!(out.join(dest.path().file_name().unwrap()));
    dest.keep();
    Ok(proof)
}
pub fn verify()->Result<Value>{
    build()?;
    let root=Path::new("examples/courtyard");
    let mut stats=json!({});
    let mut last=None;
    for name in ["empty","complete_run","chests_256","hot_swap"]{
        let result=ronin(root,&["profile","--scenario",name,"--mode","headless","--quick"])?;
        let data=&result["result"];
        let metrics=&data["metrics"];
        ensure!(data["bottleneck"]["system"].is_string() && data["ticks_per_second"].as_f64().is_some_and(|s|s>0.) && metrics["tick_ms"]["samples"]==data["ticks"] && metrics.get("gpu_ms").is_none() && data["sustained"]==false,"E_PROFILE: incomplete {name}");
        if let Some(prior)=last.as_ref(){ensure!(ronin_agent::profile::compare(prior,data).is_err(),"E_PROFILE: accepted different workloads");}
        if name=="complete_run"{
            for stage in ["js_ms","physics_ms","digest_ms","animation_ms"]{
                ensure!(metrics[stage]["max"].as_f64().is_some_and(|x|x>0.),"E_PROFILE: {stage}");
            }
        }
        if name=="hot_swap"{ensure!(metrics["asset_edit_ms"]["max"].as_f64().is_some_and(|x|x>0.),"E_PROFILE: no edits");}
        let mut regressed=data.clone();
        regressed["metrics"]["tick_ms"]["p95"]=json!(2.*metrics["tick_ms"]["p95"].as_f64().unwrap());
        let change=ronin_agent::profile::compare(data,&regressed)?;
        ensure!(change["investigate"].as_array().is_some_and(|v|v.contains(&json!("tick_ms"))),"E_PROFILE: missed known regression");
        stats[name]=json!({"bottleneck":data["bottleneck"],"ticks":data["ticks"],"digest":data["last_digest"]});
        last=Some(data.clone());
    }
    Ok(json!({"ok":true,"smoke":stats}))
}
