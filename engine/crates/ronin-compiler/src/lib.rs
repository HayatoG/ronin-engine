//! Offline authoring tools. The runtime consumes an already compiled bundle.
//! No game configuration is passed to TypeScript, esbuild or Node.
mod stage;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use stage::{Stage, text};
use std::{
    env,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    pub js: String,
    pub map: String,
}

fn tools() -> Result<PathBuf> {
    let root = if let Some(dir) = env::var_os("RONIN_TS_TOOLS") {
        PathBuf::from(dir)
    } else {
        let exe = env::current_exe()?;
        let installed = exe
            .parent()
            .context("E_TYPESCRIPT_TOOLS: executable location")?
            .join("../tools/ts");
        if installed.join("node_modules").is_dir() {
            installed
        } else if option_env!("RONIN_DISTRIBUTION").is_some() {
            // A staging build in target/release may use the local toolchain.
            // A moved SDK never consults the developer checkout.
            let bin = exe.parent().context("E_PATH: compiler")?;
            if bin.ends_with("target/release") {
                bin.join("../../tools/ts")
            } else {
                installed
            }
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/ts")
        }
    };
    let modules = root
        .join("node_modules")
        .canonicalize()
        .context("E_TYPESCRIPT_TOOLS: run npm ci --ignore-scripts in engine/tools/ts")?;
    let pinned: Value = serde_json::from_str(include_str!("../../../tools/ts/package.json"))?;
    for dep in ["typescript", "esbuild"] {
        let manifest: Value = serde_json::from_str(
            &text(&modules.join(dep).join("package.json"), 1 << 20)
                .with_context(|| format!("E_TYPESCRIPT_TOOLS: missing {dep}"))?,
        )?;
        ensure!(
            manifest["name"] == dep && manifest["version"] == pinned["dependencies"][dep],
            "E_TYPESCRIPT_TOOLS: unexpected version of {dep}"
        );
    }
    Ok(modules)
}

/// Child processes receive only trusted paths and the private working
/// directory. In particular NODE_OPTIONS, NODE_PATH and ESBUILD_BINARY_PATH
/// cannot inject a preload, resolver or replacement binary into the compiler.
fn node(stage: &Stage, tool: &Path, args: &[&str], code: &str) -> Result<()> {
    let cwd = stage.dir.path();
    let mut log = tempfile::tempfile_in(cwd)?;
    let mut command = Command::new("node");
    command
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .env("HOME", cwd)
        .env("TMPDIR", cwd)
        .env("TEMP", cwd)
        .env("TMP", cwd)
        .env("GOMEMLIMIT", "384MiB")
        .env("NO_COLOR", "1");
    for key in ["PATH", "SystemRoot", "WINDIR", "PATHEXT"] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = command
        .arg("--max-old-space-size=384")
        .arg(tool)
        .args(args)
        .spawn()
        .context("E_TYPESCRIPT_TOOLS: cannot launch local Node")?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(30) || log.metadata()?.len() > 2 << 20 {
            let _ = child.kill();
            let _ = child.wait();
            bail!("E_LIMIT: {code} exceeded time or diagnostic budget");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if !status.success() {
        log.rewind()?;
        let mut message = vec![];
        log.take(16_384).read_to_end(&mut message)?;
        let detail = String::from_utf8_lossy(&message).replace(&format!("{}/", cwd.display()), "");
        bail!("{code}: {}", detail.trim());
    }
    Ok(())
}

fn check_imports(stage: &Stage, modules: &Path) -> Result<()> {
    let api = modules.join("typescript/lib/typescript.js");
    node(
        stage,
        Path::new("imports.cjs"),
        &[api.to_str().context("E_PATH: TypeScript tools location")?],
        "E_IMPORT",
    )
}

/// Validate a complete project snapshot, then bundle the entry as a single
/// ES2020 script. The source map is external and uses project-relative names.
pub fn compile(root: &Path, entry: &str, sdk: &str) -> Result<Bundle> {
    compile_project(root, entry, sdk, false)
}

/// Use the same type checks and import policy for a release script. Discard
/// source names, comments and the private source map before returning it.
pub fn for_player(root: &Path, entry: &str, sdk: &str) -> Result<String> {
    Ok(compile_project(root, entry, sdk, true)?.js)
}
fn compile_project(root: &Path, entry: &str, sdk: &str, release: bool) -> Result<Bundle> {
    let stage = Stage::new(Some((root, entry)), sdk)?;
    let modules = tools()?;
    check_imports(&stage, &modules)?;
    node(
        &stage,
        &modules.join("typescript/bin/tsc"),
        &[
            "--project",
            "tsconfig.json",
            "--noEmit",
            "--strict",
            "--pretty",
            "false",
        ],
        "E_TYPESCRIPT",
    )?;
    node(
        &stage,
        &modules.join("esbuild/bin/esbuild"),
        &[
            entry,
            "--bundle",
            "--platform=neutral",
            "--format=iife",
            "--global-name=Ronin",
            "--target=es2020",
            "--tsconfig=tsconfig.json",
            if release {
                "--minify-whitespace"
            } else {
                "--minify-whitespace=false"
            },
            if release {
                "--legal-comments=none"
            } else {
                "--legal-comments=inline"
            },
            "--sourcemap=external",
            "--metafile=build.json",
            "--outfile=game.js",
            "--log-level=error",
            "--charset=utf8",
        ],
        "E_BUNDLE",
    )?;
    let out = stage.dir.path();
    let meta: Value = serde_json::from_str(&text(&out.join("build.json"), 2 << 20)?)?;
    let inputs = meta["inputs"]
        .as_object()
        .context("E_BUNDLE: no input metadata")?;
    ensure!(
        inputs.contains_key(entry)
            && inputs.keys().all(|p| stage.sources.contains(p))
            && meta["outputs"]["game.js"]["imports"]
                .as_array()
                .is_some_and(Vec::is_empty),
        "E_IMPORT: bundle contains external dependencies"
    );
    let js = text(&out.join("game.js"), 16 << 20)?;
    let map = text(&out.join("game.js.map"), 32 << 20)?;
    let source_map: Value = serde_json::from_str(&map)?;
    ensure!(
        source_map["version"] == 3
            && source_map["sources"].as_array().is_some_and(|names| names
                .iter()
                .all(|v| v.as_str().is_some_and(|s| stage.sources.contains(s)))),
        "E_BUNDLE: non-local source map"
    );
    Ok(Bundle { js, map })
}

/// Generate the importable SDK declaration from the same source compiled
/// into every game. The caller publishes the returned sdk.d.ts content.
pub fn declarations(sdk: &str) -> Result<String> {
    let stage = Stage::new(None, sdk)?;
    let modules = tools()?;
    check_imports(&stage, &modules)?;
    node(
        &stage,
        &modules.join("typescript/bin/tsc"),
        &[
            "--project",
            "tsconfig.json",
            "--strict",
            "--pretty",
            "false",
            "--declaration",
            "--emitDeclarationOnly",
            "--outDir",
            "types",
        ],
        "E_TYPESCRIPT",
    )?;
    text(&stage.dir.path().join("types/sdk.d.ts"), 1 << 20)
}

#[cfg(test)]
mod tests;
