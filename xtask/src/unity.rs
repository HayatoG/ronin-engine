//! Test in a disposable copy. Unity writes Library, local package state and
//! editor settings even when the C# fixtures themselves perform no writes.
use anyhow::{Context, Result, ensure};
use clap::Parser;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

const FILTER: &str = "Ronin.Forge.EditorTests.ForgeImportTests";
const PROJECT: &str = "integrations/unity";
#[derive(Parser)]
#[command(name = "cargo xtask test-unity")]
struct Options {
    #[arg(long)]
    editor: PathBuf,
    #[arg(long, default_value = "target/unity")]
    out: PathBuf,
    #[arg(long)]
    capture: bool,
}
fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        if e.file_name() == "PackageManager.policy" {
            continue;
        }
        let target = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &target)?;
        } else {
            ensure!(
                e.file_type()?.is_file(),
                "unexpected link or device in project"
            );
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

fn check(path: &Path) -> Result<()> {
    let hashes: Value = serde_json::from_slice(&fs::read(path.join("checksums.json"))?)?;
    ensure!(hashes["algorithm"] == "blake3", "unknown digest algorithm");
    for model in ["chest", "door", "narrow", "hero"] {
        for part in ["model.glb", "model.ronin.json", "report.json"] {
            let p = format!("{model}/{part}");
            ensure!(
                hashes["files"][&p] == ronin_forge::hash(&fs::read(path.join(&p))?),
                "mismatched fixture {p}"
            );
        }
    }
    Ok(())
}

fn inputs() -> Result<String> {
    fn files(dir: &Path, h: &mut blake3::Hasher) -> Result<()> {
        let mut entries = fs::read_dir(dir)?
            .map(|e| e.map(|v| v.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.sort();
        for p in entries {
            if p.file_name()
                .is_some_and(|name| name == "PackageManager.policy")
            {
                continue;
            }
            if p.is_dir() {
                files(&p, h)?;
            } else {
                let name = p.to_string_lossy().replace('\\', "/");
                h.update(&(name.len() as u64).to_le_bytes());
                h.update(name.as_bytes());
                h.update(blake3::hash(&fs::read(p)?).as_bytes());
            }
        }
        Ok(())
    }
    let mut h = blake3::Hasher::new();
    for d in ["Assets", "Packages", "ProjectSettings"] {
        files(&Path::new(PROJECT).join(d), &mut h)?;
    }
    Ok(h.finalize().to_hex().to_string())
}

pub fn verified_record() -> Result<Value> {
    let file = Path::new(".ronin/evidence/M12/unity/summary.json");
    let v: Value = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(
        v["inputs"] == inputs()?
            && v["checksums_blake3"]
                == ronin_forge::hash(&fs::read("examples/game/checksums.json")?)
            && v["ok"] == true
            && v["passed"].as_u64().unwrap_or(0) >= 6
            && v["filter"] == FILTER,
        "Unity evidence does not cover current reference project"
    );
    Ok(
        json!({"summary":file,"passed":v["passed"],"version":v["version"],"log_blake3":v["log_blake3"]}),
    )
}

fn cases(xml: &str) -> Result<Vec<String>> {
    let doc = roxmltree::Document::parse(xml)?;
    let root = doc.root_element();
    ensure!(
        root.has_tag_name("test-run")
            && root.attribute("result") == Some("Passed")
            && root.attribute("failed") == Some("0"),
        "Unity reported unsuccessful run"
    );
    let mut results = vec![];
    for case in doc.descendants().filter(|n| n.has_tag_name("test-case")) {
        let name = case.attribute("fullname").context("missing test name")?;
        ensure!(
            name.starts_with(FILTER) && case.attribute("result") == Some("Passed"),
            "invalid or skipped test: {name}"
        );
        results.push(name.to_string());
    }
    ensure!(
        !results.is_empty()
            && results.len()
                == root
                    .attribute("passed")
                    .context("missing count")?
                    .parse::<usize>()?,
        "empty or inconsistent Unity run"
    );
    Ok(results)
}

pub fn run(args: &[String]) -> Result<()> {
    let opt = Options::try_parse_from(
        std::iter::once("test-unity").chain(args.iter().map(String::as_str)),
    )?;
    ensure!(
        opt.editor.is_file(),
        "pass the editor executable with --editor"
    );
    let out = xtask::output_dir(&opt.out)?.canonicalize()?;
    let temp = tempfile::tempdir()?;
    let src = Path::new(PROJECT);
    let project = temp.path().join(PROJECT);
    for dir in ["Assets", "Packages", "ProjectSettings"] {
        copy_tree(&src.join(dir), &project.join(dir))?;
    }
    let source = Path::new("examples/game");
    check(source)?;
    let dest = temp.path().join(source);
    copy_tree(source, &dest)?;
    check(&dest)?;
    let logfile = out.join("editmode.log");
    let xml = out.join("editmode.xml");
    let mut cmd = Command::new(&opt.editor);
    let capture = out.join("capture.png");
    cmd.arg("-batchmode").env_remove("RONIN_UNITY_CAPTURE");
    if opt.capture {
        cmd.env("RONIN_UNITY_CAPTURE", &capture);
    } else {
        cmd.arg("-nographics");
    }
    let now = Instant::now();
    eprintln!("Unity EditMode: {}", out.display());
    let status = cmd
        .arg("-projectPath")
        .arg(&project)
        .args([
            "-runTests",
            "-testPlatform",
            "EditMode",
            "-testFilter",
            FILTER,
            "-testResults",
        ])
        .arg(&xml)
        .arg("-logFile")
        .arg(&logfile)
        .status()?;
    ensure!(
        status.success(),
        "Unity {status}. See {}",
        logfile.display()
    );
    let log = fs::read_to_string(&logfile)?;
    let log_lines = log
        .lines()
        .filter(|line| {
            line.starts_with("Initialize engine version:")
                || line.starts_with("Test run completed.")
                || (line.contains("corrected tangent count=") && !line.contains('/'))
        })
        .collect::<Vec<_>>();
    fs::write(out.join("editor-excerpt.txt"), log_lines.join("\n") + "\n")?;
    let raw = fs::read_to_string(&xml)?;
    let results = cases(&raw)?;
    let manifest: Value =
        serde_json::from_slice(&fs::read(project.join("Packages/manifest.json"))?)?;
    let packages: Value =
        serde_json::from_slice(&fs::read(project.join("Packages/packages-lock.json"))?)?;
    let version = fs::read_to_string(project.join("ProjectSettings/ProjectVersion.txt"))?;
    let expected = fs::read_to_string(src.join("ProjectSettings/ProjectVersion.txt"))?;
    ensure!(expected == version, "editor changed project version");
    let expected_short = version
        .lines()
        .find_map(|l| l.strip_prefix("m_EditorVersion: "))
        .context("missing editor version")?;
    ensure!(
        log.contains(&format!("Initialize engine version: {expected_short}")),
        "editor version mismatch"
    );
    for package in ["com.unity.cloud.gltfast", "com.unity.test-framework"] {
        ensure!(
            manifest["dependencies"][package].is_string()
                && manifest["dependencies"][package]
                    == packages["dependencies"][package]["version"],
            "unlocked {package}"
        );
    }
    let mut evidence = json!({"ok":true,"inputs":inputs()?,"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"version":version.trim(),
        "packages":manifest["dependencies"],"passed":results.len(),"tests":results,"duration_s":now.elapsed().as_secs_f64(),
        "filter":FILTER,"mode":"EditMode","graphics":opt.capture,"results_blake3":ronin_forge::hash(raw.as_bytes()),
        "log_blake3":ronin_forge::hash(&fs::read(logfile)?),"checksums_blake3":ronin_forge::hash(&fs::read(source.join("checksums.json"))?)});
    if opt.capture {
        let pixels = image::open(&capture)?.into_rgb8();
        ensure!(
            pixels.width() >= 64
                && pixels.height() >= 64
                && pixels.pixels().any(|p| p != pixels.get_pixel(0, 0)),
            "blank capture"
        );
        evidence["capture"] = json!({"width":pixels.width(),"height":pixels.height(),"blake3":ronin_forge::hash(&fs::read(capture)?)});
    }
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&evidence)?,
    )?;
    println!("{evidence}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_successful_process_is_insufficient() {
        let xml = format!(
            r#"<test-run failed="0" result="Passed" passed="1"><test-case fullname="{FILTER}.Scene" result="Passed"/></test-run>"#
        );
        assert_eq!(cases(&xml).unwrap().len(), 1);
        assert!(cases(&xml.replace("passed=\"1\"", "passed=\"0\"")).is_err());
        assert!(cases(&xml.replace("Passed", "Skipped")).is_err());
        assert!(cases(&xml.replace(FILTER, "ForeignTests")).is_err());
        assert!(cases("<test-run />").is_err());
    }
}
