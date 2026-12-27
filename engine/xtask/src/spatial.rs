//! R16. Inspect geometric evidence and optionally check the real ID pass.
//! Only the regression, restoration and requested contact sheet survive the run.
use crate::creation::ronin;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{env, fs, path::Path};

const AIM: &str = "--target=0,0.58,-6";
const EYE: &str = "--eye=0,1.6,-1.5";
const CHEST: &str = "reward_chest";
fn observe(root: &Path, eye: &str, aim: &str, gpu: bool, status: &str) -> Result<Value> {
    let mut args = vec![
        "observe",
        "--camera",
        "free",
        eye,
        aim,
        "--entity",
        CHEST,
        "--width",
        "640",
        "--height",
        "360",
        "--region=-1,-1,-7,1,2,-5",
    ];
    if gpu {
        args.push("--gpu");
    }
    let v = ronin(root, &args)?;
    let r = &v["result"];
    ensure!(
        serde_json::to_vec(&v)?.len() <= 65536
            && r["region"]["entities"][0]["id"] == CHEST
            && r["target"]["status"] == status,
        "E_R16: expected {status}, got {r}"
    );
    if gpu {
        let pixels = r["raster"]["target"]["pixels"]
            .as_u64()
            .context("E_R16: missing ID count")?;
        ensure!(
            (pixels > 0) == (status == "visible"),
            "E_R16: {status} {pixels} pixels"
        );
    } else {
        ensure!(r.get("raster").is_none(), "E_R16: geometry only");
    }
    Ok(
        json!({"cpu":r["target"],"ids":r["raster"]["target"],"camera":r["camera"],"backend":r["raster"]["backend"],"revision":r["revision"],"bytes":serde_json::to_vec(&v)?.len()}),
    )
}
fn capture(root: &Path, out: &str) -> Result<()> {
    ronin(
        root,
        &[
            "capture", "--camera", "free", EYE, AIM, "--width", "640", "--height", "360",
            "--no-ui", "--out", out,
        ],
    )?;
    Ok(())
}
pub fn verify() -> Result<Value> {
    crate::cargo::run(&["build", "--locked", "--offline", "-p", "ronin-cli"])?;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    crate::desktop::copy_dir(Path::new("examples/courtyard"), root)?;
    let file = root.join("scenes/courtyard.scene.json");
    let original = fs::read(&file)?;
    let mut scene: Value = serde_json::from_slice(&original)?;
    let wall = scene["entities"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["id"] == "wall_left")
        .context("E_R16: wall")?;
    wall["components"]["Transform"]["translation"] = json!([0, 0, -3.5]);
    let gpu = env::var("RONIN_OBSERVE_GPU").as_deref() == Ok("1");
    let nodes = ronin(root, &["forge", "inspect", "--asset", "garden"])?;
    let next = ronin(
        root,
        &[
            "forge", "inspect", "--asset", "garden", "--offset", "20", "--limit", "1",
        ],
    )?;
    ensure!(
        nodes["result"]["next_offset"] == 20
            && next["result"]["next_offset"] == 21
            && nodes["result"].get("recipe").is_none()
            && serde_json::to_vec(&nodes)?.len() < 65536,
        "E_PAGE: garden"
    );
    let before = observe(root, EYE, AIM, gpu, "visible")?;
    let away = observe(root, EYE, "--target=0,1.6,5", gpu, "outside_frustum")?;
    let far = observe(root, "--eye=0,1.6,110", AIM, gpu, "too_far")?;
    if gpu {
        capture(root, "before.png")?;
    }
    fs::write(&file, serde_json::to_vec(&scene)?)?;
    let hidden = observe(root, EYE, AIM, gpu, "occluded")?;
    if gpu {
        capture(root, "hidden.png")?;
    }
    fs::write(&file, original)?;
    let fixed = observe(root, EYE, AIM, gpu, "visible")?;
    ensure!(
        fixed == before
            && before["camera"] == hidden["camera"]
            && before["revision"] != hidden["revision"],
        "E_R16: camera or revision drift"
    );
    let mut comparisons = Value::Null;
    if gpu {
        capture(root, "fixed.png")?;
        let diff = |a: &str| -> Result<Value> {
            Ok(
                ronin(root, &["diff", "before.png", a, "--entity", CHEST])?["result"]["comparison"]
                    .clone(),
            )
        };
        let loss = diff("hidden.png")?;
        let restored = diff("fixed.png")?;
        ensure!(
            loss["changed"] == true
                && restored["changed"] == false
                && restored["mask_changed_pixels"] == 0,
            "E_R16: diff {loss} {restored}"
        );
        let sheet = ronin(
            root,
            &[
                "sheet",
                "--camera",
                "player",
                "--scenario",
                "complete_run",
                "--ticks",
                "24,137,248,322",
                "--width",
                "480",
                "--height",
                "270",
                "--out",
                "sheet.png",
            ],
        )?;
        ensure!(
            sheet["result"]["ticks"] == json!([24, 137, 248, 322]),
            "E_R16: sheet"
        );
        for view in ["top", "isometric"] {
            ronin(
                root,
                &[
                    "capture",
                    "--camera",
                    view,
                    "--width",
                    "480",
                    "--height",
                    "270",
                    "--out",
                    &format!("{view}.png"),
                ],
            )?;
            let meta: Value =
                serde_json::from_slice(&fs::read(root.join(format!("{view}.json")))?)?;
            ensure!(
                meta["visible_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.len() > 3)
                    && meta["camera"]["orthographic"] == true,
                "E_R16: named view {view}"
            );
        }
        if env::var("RONIN_SAVE_EVIDENCE").as_deref() == Ok("1") {
            let dest = Path::new("../.ronin/evidence/E13");
            fs::create_dir_all(dest)?;
            for name in [
                "hidden.png",
                "hidden.ids.png",
                "fixed.png",
                "fixed.ids.png",
                "sheet.png",
            ] {
                fs::copy(root.join(name), dest.join(name))?;
            }
        }
        comparisons = json!({"loss":loss,"restored":restored,"sheet":sheet["result"]});
    }
    Ok(
        json!({"schema_version":1,"ok":true,"gpu":gpu,"before":before,"away":away,"far":far,"hidden":hidden,"fixed":fixed,"comparisons":comparisons,"garden":{"count":nodes["result"]["count"],"bytes":serde_json::to_vec(&nodes)?.len()}}),
    )
}
