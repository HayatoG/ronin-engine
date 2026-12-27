//! Repeatable, input-driven workloads. Wall time and sample collection live
//! outside the simulation and cannot influence a step.
use anyhow::{Context, Result, ensure};
use ronin_assets::AssetSource;
use ronin_core::InputFrame;
use ronin_forge_bridge::source::RecipeSource;
use ronin_game::Game;
use ronin_project::Project;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

const CHEST: &str = "chest_oak";
pub struct Bench {
    pub game: Game,
    pub scenario: String,
    pub inputs: Vec<InputFrame>,
    pub completed: u64,
    pub edits: u64,
    pub load_ms: f64,
    pub last_digest: Option<String>,
    pub synthetic: bool,
    pub fixture_hash: String,
    source: Option<RecipeSource>,
    original: Project,
    root: PathBuf,
    _temp: Option<tempfile::TempDir>,
}

pub fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
impl Bench {
    pub fn new(root: &Path, name: &str) -> Result<Self> {
        let start = Instant::now();
        let mut project = ronin_project::load_runtime(root)?;
        let mut source = None;
        let mut temp = None;
        let mut dir = root.to_owned();
        let synthetic = matches!(name, "empty" | "chests_256" | "hot_swap");
        let (scene, seed, inputs) = if synthetic {
            let n = match name {
                "empty" => 0,
                "hot_swap" => 2,
                _ => 256,
            };
            project.program = None;
            project.language = "rust".into();
            if n > 0 {
                ensure!(
                    project.assets.contains_key(CHEST),
                    "E_REFERENCE: workload needs chest_oak"
                );
            }
            if n == 2 {
                let path = &project.manifest[CHEST].source;
                ronin_project::read_local(root, path, 16 << 20)?;
                source = Some(RecipeSource::open(&root.join(path))?);
            }
            let entities = (0..n)
                .map(|i| {
                    let x = if n == 2 {
                        i as f32 * 2. - 1.
                    } else {
                        (i % 16) as f32 * 1.65 - 12.375
                    };
                    let z = if n == 2 {
                        0.
                    } else {
                        (i / 16) as f32 * 1.25 - 9.375
                    };
                    let mut comp =
                        json!({"Renderable":{"asset":CHEST},"Transform":{"translation":[x,0.,z]}});
                    if n == 2 {
                        comp["Collider"] = json!({"source":"asset"});
                    }
                    json!({"id":format!("case_{i:03}"),"components":comp})
                })
                .collect::<Vec<_>>();
            let stage = tempfile::tempdir()?;
            dir = stage.path().to_owned();
            fs::create_dir(dir.join("scenes"))?;
            fs::write(
                dir.join("scenes/bench.scene.json"),
                serde_json::to_vec(
                    &json!({"schema_version":1,"scene_id":"bench","entities":entities}),
                )?,
            )?;
            temp = Some(stage);
            (
                "bench".into(),
                project.seed,
                vec![InputFrame::default(); 120],
            )
        } else {
            let spec = ronin_testkit::load(root, name)?;
            (spec.fixture.clone(), spec.seed, spec.frames()?)
        };
        let game = Game::from_project(&dir, project.clone(), &scene, seed)?;
        let fixture_hash = ronin_core::digest(&(name, seed, &inputs, "profile.v1"))?;
        Ok(Self {
            game,
            scenario: name.into(),
            root: dir,
            source,
            inputs,
            original: project,
            synthetic,
            fixture_hash,
            completed: 0,
            edits: 0,
            last_digest: None,
            _temp: temp,
            load_ms: ms(start),
        })
    }
    pub fn step(&mut self) -> Result<Value> {
        let mut reload = 0.;
        if self.game.tick() == self.inputs.len() as u64 {
            let start = Instant::now();
            self.game = Game::from_project(
                &self.root,
                self.original.clone(),
                &self.game.scene,
                self.game.seed,
            )?;
            reload = ms(start);
        }
        let input = &self.inputs[self.game.tick() as usize];
        let mut edit = 0.;
        if let Some(source) = self.source.as_mut()
            && self.game.tick().is_multiple_of(6)
        {
            let start = Instant::now();
            let width = if (self.game.tick() / 6).is_multiple_of(2) {
                1.45
            } else {
                1.15
            };
            source.set("width_m", width)?;
            let change = source.prepare(CHEST.into())?;
            let update = self
                .game
                .stage_asset(change, &self.game.project.assets[CHEST].revision)?;
            self.game.apply_asset(update, input, |_| Ok(()))?;
            edit = ms(start);
            self.edits += 1;
        } else {
            self.game.step(input)?;
        }
        if self.game.tick() == self.inputs.len() as u64 {
            let digest = self.game.sim.digest();
            if let Some(last) = &self.last_digest
                && self.source.is_none()
            {
                ensure!(digest == last, "E_PROFILE: inconsistent repeat");
            }
            self.last_digest = Some(digest.to_owned());
            self.completed += 1;
        }
        let mut row = self.game.last_timings();
        row["asset_edit_ms"] = json!((edit - row["tick_ms"].as_f64().unwrap_or(0.)).max(0.));
        row["restart_ms"] = json!(reload);
        Ok(row)
    }
    pub fn metadata(&self, mode: &str) -> Result<Value> {
        let mut hasher = blake3::Hasher::new();
        std::io::copy(&mut fs::File::open(std::env::current_exe()?)?, &mut hasher)?;
        let hash = hasher.finalize().to_hex().to_string();
        let host = machine();
        let assets = self
            .original
            .assets
            .iter()
            .map(|(id, item)| (id, &item.revision.0))
            .collect::<BTreeMap<_, _>>();
        Ok(
            json!({"schema_version":1,"mode":mode,"scenario":self.scenario,"revision":self.original.revision,
            "assets":assets,"fixture_hash":self.fixture_hash,"seed":self.game.seed,"project":self.original.id,"tick_hz":60,"cycle_ticks":self.inputs.len(),
            "load_ms":self.load_ms,"device":host,"build":{"version":env!("CARGO_PKG_VERSION"),"profile":if cfg!(debug_assertions){"debug"}else{"release"},"executable_blake3":hash}}),
        )
    }
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(program).args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}
fn machine() -> Value {
    let mut info = json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"threads":std::thread::available_parallelism().ok().map(|n|n.get()),"energy":"unknown"});
    if cfg!(target_os = "macos") {
        info["chip"] = json!(output(
            "/usr/sbin/sysctl",
            &["-n", "machdep.cpu.brand_string"]
        ));
        info["model"] = json!(output("/usr/sbin/sysctl", &["-n", "hw.model"]));
        info["os_version"] = json!(output("/usr/bin/sw_vers", &["-productVersion"]));
        info["energy"] = json!(
            output("/usr/bin/pmset", &["-g", "batt"])
                .and_then(|t| t.lines().next().map(String::from))
        );
    }
    info
}
pub fn resident() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let s = fs::read_to_string("/proc/self/status").ok()?;
        return s
            .lines()
            .find_map(|l| l.strip_prefix("VmRSS:"))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(1024);
    }
    output(
        "/bin/ps",
        &["-o", "rss=", "-p", &std::process::id().to_string()],
    )?
    .parse::<u64>()
    .ok()?
    .checked_mul(1024)
}

#[derive(Default, Clone)]
pub struct Samples(BTreeMap<String, Vec<f64>>);
impl Samples {
    pub fn push(&mut self, data: &Value) {
        if let Some(obj) = data.as_object() {
            for (k, v) in obj {
                if let Some(n) = v.as_f64().filter(|n| n.is_finite()) {
                    self.0.entry(k.clone()).or_default().push(n);
                }
            }
        }
    }
    pub fn summary(&self) -> Value {
        let mut result = json!({});
        for (name, v) in &self.0 {
            let mut row = v.clone();
            row.sort_by(f64::total_cmp);
            let q = |p: usize| row[(row.len() * p).div_ceil(100) - 1];
            result[name] = json!({"samples":row.len(),"mean":row.iter().sum::<f64>()/row.len() as f64,"p50":q(50),"p95":q(95),"p99":q(99),"max":row.last()});
        }
        result
    }
}
pub fn finish(data: &mut Value) -> Result<()> {
    let largest = |names: &[&str]| {
        names
            .iter()
            .filter_map(|&name| Some((name.to_string(), data["metrics"][name]["mean"].as_f64()?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(name, mean)| json!({"system":name,"mean_ms":mean}))
    };
    let active = largest(&[
        "scheduler_ms",
        "controller_ms",
        "js_ms",
        "physics_ms",
        "post_physics_ms",
        "digest_ms",
        "animation_ms",
        "commit_ms",
        "ecs_ms",
        "publish_ms",
        "asset_edit_ms",
        "extract_ms",
        "ui_ms",
        "prepare_ms",
        "encode_ms",
        "gpu_ms",
        "restart_ms",
        "other_ms",
    ])
    .context("E_PROFILE: missing samples")?;
    let wait = largest(&["present_ms", "acquire_ms", "wait_ms", "event_loop_ms"]);
    data["bottleneck"] = active;
    data["largest_wait"] = json!(wait);
    let metric = if data["mode"] == "headless" {
        "tick_ms"
    } else {
        "frame_ms"
    };
    let p = data["metrics"][metric]["p95"]
        .as_f64()
        .context("E_PROFILE: missing duration")?;
    let mean = data["bottleneck"]["mean_ms"].as_f64().unwrap();
    data["summary"] = json!(format!(
        "{} · {} · {} p95 {:.3} ms · maior custo médio {} {:.3} ms",
        data["scenario"].as_str().unwrap(),
        data["mode"].as_str().unwrap(),
        metric,
        p,
        data["bottleneck"]["system"].as_str().unwrap(),
        mean
    ));
    Ok(())
}
pub fn headless(root: &Path, name: &str, repetitions: usize) -> Result<Value> {
    headless_with(root, name, repetitions, || Ok(()))
}
pub fn headless_with(
    root: &Path,
    name: &str,
    repetitions: usize,
    check: impl Fn() -> Result<()>,
) -> Result<Value> {
    ensure!(
        (1..=100).contains(&repetitions),
        "E_LIMIT: 1..100 repetitions"
    );
    let mut bench = Bench::new(root, name)?;
    let mut report = bench.metadata("headless")?;
    let n = bench.inputs.len();
    for _ in 0..n {
        check()?;
        bench.step()?;
    }
    let mut timings = Samples::default();
    let mut cycles = Samples::default();
    let mut elapsed = 0.;
    let mut digests = vec![];
    for _ in 0..repetitions {
        let start = Instant::now();
        for _ in 0..n {
            check()?;
            timings.push(&bench.step()?);
        }
        let cycle = ms(start);
        elapsed += cycle;
        cycles.push(&json!({"cycle_ms":cycle,"rss_bytes":resident()}));
        digests.push(bench.last_digest.clone());
    }
    report["metrics"] = timings.summary();
    report["metrics"]
        .as_object_mut()
        .unwrap()
        .extend(cycles.summary().as_object().unwrap().clone());
    report["config"] = json!({"warmup_cycles":1,"repetitions":repetitions,"backend":"none","quality":"simulation","resolution":null});
    let ticks = n * repetitions;
    report["ticks"] = json!(ticks);
    report["ticks_per_second"] = json!(ticks as f64 * 1000. / elapsed);
    report["realtime_factor"] = json!(ticks as f64 * 1000. / (60. * elapsed));
    report["digests_blake3"] = json!(ronin_core::digest(&digests)?);
    report["last_digest"] = json!(bench.last_digest);
    finish(&mut report)?;
    Ok(report)
}
pub fn compare(old: &Value, new: &Value) -> Result<Value> {
    let old = old.get("result").unwrap_or(old);
    for key in [
        "mode",
        "scenario",
        "fixture_hash",
        "config",
        "device",
        "seed",
    ] {
        ensure!(old[key] == new[key], "E_PROFILE_INCOMPARABLE: {key}");
    }
    ensure!(
        old["build"]["profile"] == new["build"]["profile"],
        "E_PROFILE_INCOMPARABLE: profile"
    );
    let mut ratios = json!({});
    let mut alerts = vec![];
    for (name, metric) in new["metrics"].as_object().context("E_PROFILE")? {
        let key = if name.ends_with("_bytes") {
            "max"
        } else {
            "p95"
        };
        if let (Some(a), Some(b)) = (old["metrics"][name][key].as_f64(), metric[key].as_f64())
            && a > 0.
        {
            ratios[name] = json!(b / a);
            if b > a * 1.2 && (name.ends_with("_bytes") || name.ends_with("_ms")) {
                alerts.push(name);
            }
        }
    }
    Ok(
        json!({"from_build":old["build"],"from_revision":old["revision"],"to_revision":new["revision"],"ratios":ratios,"investigate":alerts}),
    )
}
