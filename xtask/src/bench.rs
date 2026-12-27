//! CPU-only, per-operation subprocess benchmarks. Never include startup,
//! scene staging or output inspection in the wall time of the operation.
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use image::{
    ImageEncoder,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use ronin_asset::{
    AssetBundle, Material, Mesh, Node, Primitive,
    pbr::{Image, TextureSlot},
};
use ronin_document::recipe::Recipe;
use ronin_forge::{
    SourceAsset,
    edit::{Operation, scales},
    model::Builder,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    hint::black_box,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Instant,
};

const CHEST: &str = include_str!("../../examples/chest/chest.forge.json");
const CASES: [&str; 6] = [
    "grid_10k",
    "grid_100k",
    "grid_1m",
    "instances",
    "animated",
    "texture",
];
const LONG_NS: u64 = 100_000_000;

#[derive(Parser)]
#[command(name = "cargo xtask bench-assets")]
struct Options {
    /// Small smoke run. Never comparable with a full baseline.
    #[arg(long)]
    quick: bool,
    /// Parent of a fresh directory for this report.
    #[arg(long, default_value = "target/bench-assets")]
    out: PathBuf,
    /// Existing report from the same host.
    #[arg(long)]
    baseline: Option<PathBuf>,
    /// Additional report used to identify repeated regressions.
    #[arg(long, requires = "baseline")]
    previous: Option<PathBuf>,
}

fn texture(size: u32) -> Result<Vec<u8>> {
    // High-frequency deterministic pixels keep the encoded copy substantial.
    let mut state = 0x7ba1d4c3u32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for px in pixels.as_chunks_mut::<4>().0 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        px.copy_from_slice(&state.to_le_bytes());
        px[3] = 255;
    }
    let mut bytes = vec![];
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::NoFilter)
        .write_image(&pixels, size, size, image::ExtendedColorType::Rgba8)?;
    Ok(bytes)
}

struct Scene {
    width: u32,
    height: u32,
    side: u32,
    image: Option<Arc<[u8]>>,
    recipe: Option<Recipe>,
}

impl Scene {
    fn load(case: &str, quick: bool, root: &Path) -> Result<Self> {
        let (width, height) = match case {
            "grid_10k" | "texture" => (100, 50),
            "grid_100k" => (250, 200),
            "grid_1m" => (1000, 500),
            "instances" | "animated" => (10, 5),
            _ => bail!("unknown case"),
        };
        let (width, height) = if quick { (12, 8) } else { (width, height) };
        Ok(Self {
            width,
            height,
            side: if case == "instances" {
                if quick { 2 } else { 20 }
            } else {
                1
            },
            image: if case == "texture" {
                Some(fs::read(root.join("texture.png"))?.into())
            } else {
                None
            },
            recipe: if case == "animated" {
                Some(serde_json::from_str(CHEST)?)
            } else {
                None
            },
        })
    }

    fn build(&self, builder: &mut Builder) -> Result<AssetBundle> {
        if let Some(recipe) = &self.recipe {
            return builder.build(recipe);
        }
        let (w, h) = (self.width, self.height);
        let n = ((w + 1) * (h + 1)) as usize;
        let mut prim = Primitive {
            positions: Vec::with_capacity(n),
            normals: vec![[0., 0., 1.]; n],
            uvs: Vec::with_capacity(n),
            indices: Vec::with_capacity((6 * w * h) as usize),
            material: Some(0),
            ..Default::default()
        };
        for y in 0..=h {
            for x in 0..=w {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                prim.positions.push([u, v, 0.]);
                prim.uvs.push([u, v]);
                if x < w && y < h {
                    let a = y * (w + 1) + x;
                    let b = a + w + 1;
                    prim.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
                }
            }
        }
        let mut mat = Material {
            id: "grid".into(),
            ..Default::default()
        };
        if let Some(bytes) = &self.image {
            mat.surface.base_color_texture = Some(TextureSlot {
                image: Image {
                    mime_type: "image/png".into(),
                    bytes: bytes.clone(),
                },
                sampler: Default::default(),
                tex_coord: 0,
            });
        }
        let mut bundle = AssetBundle {
            revision: "bench-v1".into(),
            meshes: vec![Mesh {
                id: "grid".into(),
                primitives: vec![prim],
            }],
            materials: vec![mat],
            ..Default::default()
        };
        for i in 0..self.side * self.side {
            bundle.nodes.push(Node {
                id: format!("part_{i}"),
                mesh: Some(0),
                translation: [
                    (i % self.side) as f32 * 1.05,
                    (i / self.side) as f32 * 1.05,
                    0.,
                ],
                ..Default::default()
            });
        }
        bundle.validate()?;
        Ok(bundle)
    }
}

fn stage(case: &str, quick: bool, root: &Path) -> Result<Value> {
    let size = if quick { 256 } else { 4096 };
    if case == "texture" {
        fs::write(root.join("texture.png"), texture(size)?)?;
    }
    let scene = Scene::load(case, quick, root)?;
    let asset = scene.build(&mut Builder::default())?;
    let unique: usize = asset
        .meshes
        .iter()
        .flat_map(|m| &m.primitives)
        .map(|p| p.indices.len() / 3)
        .sum();
    let drawn: usize = asset
        .nodes
        .iter()
        .filter_map(|n| n.mesh)
        .flat_map(|i| &asset.meshes[i].primitives)
        .map(|p| p.indices.len() / 3)
        .sum();
    let bytes = ronin_gltf::encode(&asset)?;
    fs::write(root.join("scene.glb"), &bytes)?;
    let image = if let Some(src) = &scene.image {
        let slot = asset.materials[0]
            .surface
            .base_color_texture
            .as_ref()
            .context("missing texture")?;
        ensure!(
            Arc::ptr_eq(src, &slot.image.bytes),
            "texture was copied in memory"
        );
        json!({"size":size,"rgba_bytes":size*size*4,"png_bytes":src.len(),"shared_source":true})
    } else {
        Value::Null
    };
    Ok(
        json!({"triangles":unique,"drawn_triangles":drawn,"instances":asset.nodes.len(),
        "meshes":asset.meshes.len(),"clips":asset.clips.len(),"texture":image,
        "input_bytes":bytes.len(),"blake3":ronin_forge::hash(&bytes)}),
    )
}

fn stats(ns: &[u64]) -> (f64, u64) {
    let mut sorted = ns.to_vec();
    sorted.sort_unstable();
    let n = ns.len();
    let med = (sorted[(n - 1) / 2] as f64 + sorted[n / 2] as f64) * 0.5;
    (med, sorted[(n * 95).div_ceil(100) - 1])
}

fn measure<T>(
    quick: bool,
    mut op: impl FnMut(usize) -> Result<T>,
    describe: impl Fn(&T) -> Result<Value>,
) -> Result<Value> {
    let mut once = |i| -> Result<(T, u64)> {
        let t = Instant::now();
        let v = black_box(op(i)?);
        Ok((v, t.elapsed().as_nanos() as u64))
    };
    let warmups = if quick { 1 } else { 3 };
    let mut warm = vec![];
    for i in 0..warmups {
        warm.push(once(i)?.1);
    }
    let long = stats(&warm).0 >= LONG_NS as f64;
    let count = if quick {
        2
    } else if long {
        3
    } else {
        20
    };
    let mut samples = vec![];
    let mut meta = Value::Null;
    for i in 0..count {
        let (v, ns) = once(i + warmups)?;
        samples.push(ns);
        if i + 1 == count {
            meta = describe(&v)?;
        }
    }
    let (median, p95) = stats(&samples);
    meta["warmup_ns"] = json!(warm);
    meta["samples_ns"] = json!(samples);
    meta["median_ns"] = json!(median);
    meta["p95_ns"] = json!(p95);
    meta["repetitions"] = json!(count);
    meta["long"] = json!(long);
    Ok(meta)
}

fn worker(case: &str, operation: &str, quick: bool, root: &Path) -> Result<Value> {
    ensure!(CASES.contains(&case), "invalid benchmark case");
    let path = root.join("scene.glb");
    let out = tempfile::tempdir()?;
    let target = if case == "animated" { "base" } else { "part_0" };
    let ops = [Operation::scale_local(target, [1.15; 3])];
    let memory =
        |v: &Value| -> Result<Value> { Ok(json!({"output_bytes":serde_json::to_vec(v)?.len()})) };
    match operation {
        "open_cold" => measure(
            quick,
            |_| SourceAsset::open(&path),
            |src| Ok(json!({"output_bytes":src.bytes().len()})),
        ),
        "inspect_warm" => {
            let src = SourceAsset::open(&path)?;
            measure(quick, |_| src.inspect(), memory)
        }
        "edit_warm" | "edit_cold" => {
            let src = if operation == "edit_warm" {
                Some(SourceAsset::open(&path)?)
            } else {
                None
            };
            measure(
                quick,
                |_| match &src {
                    Some(open) => scales(open, &ops),
                    None => scales(&SourceAsset::open(&path)?, &ops),
                },
                |changes| {
                    ensure!(
                        changes.len() == 1 && changes.values().next() == Some(&[1.15; 3]),
                        "incorrect selective edit"
                    );
                    Ok(json!({"output_bytes":serde_json::to_vec(changes)?.len(),"changed_nodes":1}))
                },
            )
        }
        "rebuild_cold" | "rebuild_warm" => {
            let scene = Scene::load(case, quick, root)?;
            let mut b = Builder::default();
            measure(
                quick,
                |_| {
                    if operation == "rebuild_cold" {
                        b = Builder::default();
                    }
                    let bundle = scene.build(&mut b)?;
                    Ok((bundle, b.hits, b.misses, b.packed_reused, b.packed_rebuilt))
                },
                |(bundle, h, m, reused, rebuilt)| {
                    let cache = if h + m > 0 {
                        json!({"hits":h,"misses":m,"hit_rate":*h as f64/(h+m) as f64,
                       "packed_reused":reused,"packed_rebuilt":rebuilt})
                    } else {
                        Value::Null
                    };
                    Ok(json!({"meshes":bundle.meshes.len(),"cache":cache}))
                },
            )
        }
        "preview_cold" => {
            let views = ["iso".to_owned()];
            measure(
                quick,
                |i| {
                    let dir = out.path().join(i.to_string());
                    let report =
                        ronin_forge::preview::preview(&path, &dir, &views, "cpu", 512, 0.5, None)?;
                    Ok((dir, report))
                },
                |(dir, report)| {
                    let mut n = 0;
                    for item in fs::read_dir(dir)? {
                        n += item?.metadata()?.len();
                    }
                    Ok(json!({"output_bytes":n,"metrics":report["metrics"]}))
                },
            )
        }
        "export_warm" => {
            let scene = Scene::load(case, quick, root)?;
            let asset = scene.build(&mut Builder::default())?;
            let destination = out.path().join("export.glb");
            measure(
                quick,
                |_| {
                    let bytes = ronin_gltf::encode(&asset)?;
                    ronin_forge::storage::publish(&destination, &bytes, true)?;
                    Ok(bytes.len())
                },
                |n| {
                    ensure!(fs::metadata(&path)?.len() == *n as u64, "GLB size changed");
                    Ok(json!({"output_bytes":n}))
                },
            )
        }
        _ => bail!("unknown benchmark operation"),
    }
}

fn command(exe: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(exe).args(args).output().ok()?;
    let value = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !value.is_empty()).then_some(value)
}

fn metadata() -> Result<Value> {
    let mut cpu = command("sysctl", &["-n", "machdep.cpu.brand_string"]);
    let mut ram = command("sysctl", &["-n", "hw.memsize"]).and_then(|v| v.parse::<u64>().ok());
    let mut gpu = None;
    if cfg!(target_os = "macos") {
        if let Some(s) = command("system_profiler", &["SPDisplaysDataType", "-json"]) {
            let doc: Value = serde_json::from_str(&s)?;
            gpu = doc["SPDisplaysDataType"][0]["_name"]
                .as_str()
                .map(str::to_owned);
        }
    } else if cfg!(target_os = "linux") {
        cpu = fs::read_to_string("/proc/cpuinfo")?.lines().find_map(|l| {
            l.strip_prefix("model name")?
                .split_once(':')
                .map(|(_, v)| v.trim().to_owned())
        });
        ram = fs::read_to_string("/proc/meminfo")?.lines().find_map(|l| {
            l.strip_prefix("MemTotal:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
                .map(|k| k * 1024)
        });
        gpu = command("lspci", &[]).and_then(|v| {
            v.lines()
                .find(|l| l.contains("VGA compatible controller"))
                .map(str::to_owned)
        });
    } else if cfg!(windows) {
        cpu = env::var("PROCESSOR_IDENTIFIER").ok();
        ram = command(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
            ],
        )
        .and_then(|s| s.parse().ok());
        gpu = command(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_VideoController).Name",
            ],
        );
    }
    let host = command("hostname", &[]).map(|n| ronin_forge::hash(n.as_bytes()));
    let dirty = command("git", &["status", "--porcelain"]).is_some();
    Ok(json!({
        "commit":command("git",&["rev-parse","HEAD"]), "dirty":dirty,
        "lock_blake3":ronin_forge::hash(&fs::read("Cargo.lock")?),
        "rustc":command("rustc",&["-Vv"]), "profile":"release", "backend":"cpu",
        "gpu_measured":false,"host":{"id":host,"os":env::consts::OS,"arch":env::consts::ARCH,
            "kernel":command("uname",&["-r"]), "product_version":command("sw_vers",&["-productVersion"]),
            "cpu":cpu,"memory_bytes":ram,"gpu":gpu},
        "available_threads":std::thread::available_parallelism()?.get(),"benchmark_threads":1,
        "time_unix_s":std::time::UNIX_EPOCH.elapsed()?.as_secs()
    }))
}

fn rss(log: &str) -> Option<u64> {
    log.lines().find_map(|line| {
        if let Some(n) = line.trim().strip_suffix("maximum resident set size") {
            n.trim().parse().ok()
        } else {
            line.trim()
                .strip_prefix("Maximum resident set size (kbytes):")?
                .trim()
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        }
    })
}

fn isolated(case: &str, operation: &str, quick: bool, root: &Path) -> Result<Value> {
    let exe = env::current_exe()?;
    let timed = cfg!(target_os = "macos")
        || (cfg!(target_os = "linux") && Path::new("/usr/bin/time").is_file());
    let mut cmd = if timed {
        let mut c = Command::new("/usr/bin/time");
        c.env("LC_ALL", "C")
            .arg(if cfg!(target_os = "macos") {
                "-l"
            } else {
                "-v"
            })
            .arg(&exe);
        c
    } else {
        Command::new(&exe)
    };
    let output = cmd
        .args([
            "bench-assets",
            "--internal",
            case,
            operation,
            if quick { "quick" } else { "full" },
        ])
        .arg(root)
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "{case}/{operation} failed: {stderr}"
    );
    let mut result: Value = serde_json::from_slice(&output.stdout)?;
    let peak = rss(&stderr);
    ensure!(
        !timed || peak.is_some_and(|n| n > 0),
        "missing RSS measurement"
    );
    result["peak_rss_bytes"] = json!(peak);
    result["rss_source"] = if timed {
        json!("/usr/bin/time")
    } else {
        Value::Null
    };
    Ok(result)
}

fn compare(report: &Value, baseline: &Value, previous: Option<&Value>) -> Result<Value> {
    for other in std::iter::once(baseline).chain(previous) {
        ensure!(
            report["environment"]["host"]["id"].is_string()
                && report["environment"]["host"] == other["environment"]["host"]
                && report["quick"] == other["quick"]
                && report["schema"] == other["schema"]
                && report["environment"]["backend"] == other["environment"]["backend"],
            "E_BENCH_BASELINE: requires matching host, backend, schema and run mode"
        );
    }
    let mut changes = vec![];
    for (case, data) in report["cases"].as_object().context("missing cases")? {
        for (op, record) in data["operations"]
            .as_object()
            .context("missing operations")?
        {
            for metric in ["median_ns", "p95_ns", "peak_rss_bytes"] {
                let Some(actual) = record[metric].as_f64() else {
                    continue;
                };
                let value = |r: &Value| r["cases"][case]["operations"][op][metric].as_f64();
                let Some(base) = value(baseline).filter(|v| *v > 0.) else {
                    continue;
                };
                if actual > 1.20 * base {
                    changes.push(json!({"case":case,"operation":op,"metric":metric,
                        "ratio":actual/base,"investigate":previous.and_then(value).is_some_and(|x|x>1.20*base)}));
                }
            }
        }
    }
    Ok(json!({"baseline_commit":baseline["environment"]["commit"],"above_20_percent":changes}))
}

pub fn run(args: &[String]) -> Result<()> {
    if cfg!(debug_assertions) {
        let status = Command::new("cargo")
            .args([
                "run",
                "--quiet",
                "--offline",
                "--locked",
                "--release",
                "-p",
                "xtask",
                "--",
                "bench-assets",
            ])
            .args(args)
            .status()?;
        ensure!(status.success(), "release benchmark failed");
        return Ok(());
    }
    if let [flag, case, operation, mode, path] = args
        && flag == "--internal"
    {
        println!(
            "{}",
            worker(case, operation, mode == "quick", Path::new(path))?
        );
        return Ok(());
    }
    let opts =
        Options::parse_from(std::iter::once("bench-assets").chain(args.iter().map(String::as_str)));
    let read = |path: &PathBuf| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(path)?)?) };
    let baseline = opts.baseline.as_ref().map(read).transpose()?;
    let previous = opts.previous.as_ref().map(read).transpose()?;
    let mut report = json!({"schema":1,"quick":opts.quick,"environment":metadata()?,
        "long_threshold_ns":LONG_NS,"cases":{},"complete":false});
    fs::create_dir_all(&opts.out)?;
    let run = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(&opts.out)?
        .keep();
    let path = run.join("report.json");
    eprintln!("Writing {}", path.display());
    let save =
        |v: &Value| ronin_forge::storage::publish(&path, &serde_json::to_vec_pretty(v)?, true);
    for case in CASES {
        if opts.quick && matches!(case, "grid_100k" | "grid_1m") {
            continue;
        }
        let temp = tempfile::tempdir()?;
        let scene = stage(case, opts.quick, temp.path())?;
        report["cases"][case] = json!({"scene":scene,"operations":{}});
        for op in [
            "open_cold",
            "inspect_warm",
            "edit_cold",
            "edit_warm",
            "rebuild_cold",
            "rebuild_warm",
            "preview_cold",
            "export_warm",
        ] {
            if op == "rebuild_warm" && case != "animated" {
                continue;
            }
            let result = isolated(case, op, opts.quick, temp.path())?;
            eprintln!("{case} {op} median {} ns", result["median_ns"]);
            report["cases"][case]["operations"][op] = result;
            save(&report)?;
        }
    }
    if let Some(base) = baseline {
        report["comparison"] = compare(&report, &base, previous.as_ref())?;
    }
    report["complete"] = json!(true);
    save(&report)?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_rank_and_rss_units() {
        assert_eq!(stats(&[9, 3, 1]), (3., 9));
        assert_eq!(stats(&(1..=20).collect::<Vec<_>>()), (10.5, 19));
        assert_eq!(rss("  42000  maximum resident set size\n"), Some(42000));
        assert_eq!(rss("Maximum resident set size (kbytes): 32"), Some(32768));
        assert_eq!(rss("unknown"), None);
    }
    #[test]
    fn thresholds_require_repetition_and_same_host() -> Result<()> {
        let report = |host: &str, v: u32| json!({"environment":{"host":{"id":host}},"cases":{"scene":{"operations":{"edit":{"median_ns":v}}}}});
        let base = report("a", 100);
        assert!(compare(&base, &report("b", 90), None).is_err());
        let high = report("a", 125);
        let result = compare(&high, &base, Some(&report("a", 120)))?;
        assert_eq!(result["above_20_percent"][0]["investigate"], false);
        let result = compare(&high, &base, Some(&high))?;
        assert_eq!(result["above_20_percent"][0]["investigate"], true);
        Ok(())
    }
}
