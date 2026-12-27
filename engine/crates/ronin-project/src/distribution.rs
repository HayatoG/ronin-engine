//! Desktop package integrity for a stable, local installation. BLAKE3 detects
//! damage and missing content. The manifest is not an authenticity signature.
//! Never open a payload path taken from the manifest: enumerate the actual
//! files, check their kind and compare against the expected relative paths.
use super::{Project, check_id, check_path, hash, load_runtime};
use anyhow::{Context, Result, ensure};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env::consts::{ARCH, EXE_SUFFIX, OS},
    fs::{self, File, Metadata},
    io::{ErrorKind, Read, Write},
    path::Path,
};

pub const SCRIPT: &str = "scripts/game.js";
const MANIFEST: &str = "manifest.json";
const CHECKSUMS: &str = "checksums.blake3";
const ENGINE: &str = env!("CARGO_PKG_VERSION");
const NOTICES: [&str; 3] = ["THIRD_PARTY_NOTICES.txt", "LICENCAS.txt", "Ubuntu-Font.txt"];
const LIMIT: u64 = 16 << 20;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[schemars(range(min = 1, max = 1))]
    schema_version: u32,
    #[schemars(regex(pattern = "^[a-zA-Z0-9_-]+$"))]
    project_id: String,
    #[schemars(length(min = 1, max = 128), regex(pattern = "^[a-zA-Z0-9+_.-]+$"))]
    game_version: String,
    engine_version: String,
    os: String,
    arch: String,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// Portable package-relative path with forward slashes.
    #[schemars(length(min = 1, max = 4096))]
    path: String,
    bytes: u64,
    #[schemars(regex(pattern = "^[a-f0-9]{64}$"))]
    blake3: String,
}

pub fn schema() -> Value {
    json!(schema_for!(Manifest))
}

fn player() -> String {
    format!("ronin-player{EXE_SUFFIX}")
}

fn check_header(header: &Manifest) -> Result<()> {
    check_id(&header.project_id).context("E_PACKAGE_INTEGRITY: project ID")?;
    ensure!(
        header.schema_version == 1
            && header.engine_version == ENGINE
            && header.os == OS
            && header.arch == ARCH,
        "E_PACKAGE_INTEGRITY: incompatible schema, engine or host"
    );
    let version = &header.game_version;
    ensure!(
        (1..=128).contains(&version.len())
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+_.-".contains(&b)),
        "E_PACKAGE_INTEGRITY: game version"
    );
    Ok(())
}

fn inspect(path: &Path, label: &str) -> Result<Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|e| {
        let code = if e.kind() == ErrorKind::NotFound {
            "E_PACKAGE_MISSING"
        } else {
            "E_PACKAGE_INTEGRITY"
        };
        anyhow::anyhow!("{code}: {label} ({e})")
    })?;
    ensure!(
        meta.is_file() || meta.is_dir(),
        "E_PACKAGE_INTEGRITY: link or special entry {label}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            !meta.is_file() || meta.nlink() == 1,
            "E_PACKAGE_INTEGRITY: linked file {label}"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "E_PACKAGE_INTEGRITY: reparse point {label}"
        );
    }
    Ok(meta)
}

fn read_control(dir: &Path, name: &str, limit: u64) -> Result<Vec<u8>> {
    let path = dir.join(name);
    let meta = inspect(&path, name)?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "E_PACKAGE_INTEGRITY: invalid {name}"
    );
    let mut data = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 == meta.len(),
        "E_PACKAGE_INTEGRITY: changed {name}"
    );
    Ok(data)
}

fn readme(name: &str) -> bool {
    name.starts_with("LEIA-ME") && name.ends_with(".txt") && !name.contains('/')
}

fn inventory(dir: &Path) -> Result<BTreeMap<String, Entry>> {
    let exe = player();
    let mut entries = BTreeMap::new();
    let mut stack = vec![(String::new(), 0)];
    let mut names = BTreeSet::new();
    let mut remaining = 8u64 << 30;
    while let Some((prefix, depth)) = stack.pop() {
        ensure!(
            depth <= 24,
            "E_PACKAGE_INTEGRITY: excessive directory depth"
        );
        for entry in
            fs::read_dir(dir.join(&prefix)).context("E_PACKAGE_INTEGRITY: list directory")?
        {
            let entry = entry.context("E_PACKAGE_INTEGRITY: directory entry")?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("E_PACKAGE_INTEGRITY: non-UTF-8 path"))?;
            let path = format!("{prefix}{name}");
            check_path(&path).context("E_PACKAGE_INTEGRITY: invalid path")?;
            let meta = inspect(&entry.path(), &path)?;
            if name == ".DS_Store" && meta.is_file() {
                continue;
            }
            ensure!(
                path.len() <= 4096 && names.len() < 65536 && names.insert(path.to_lowercase()),
                "E_PACKAGE_INTEGRITY: excessive or ambiguous path {path}"
            );
            if meta.is_dir() {
                ensure!(
                    path == "Content" || path.starts_with("Content/"),
                    "E_PACKAGE_INTEGRITY: unexpected directory {path}"
                );
                stack.push((format!("{path}/"), depth + 1));
                continue;
            }
            if path == MANIFEST || path == CHECKSUMS {
                continue;
            }
            ensure!(
                path == exe
                    || path.starts_with("Content/")
                    || NOTICES.contains(&path.as_str())
                    || readme(&path),
                "E_PACKAGE_INTEGRITY: unexpected file {path}"
            );
            let bytes = meta.len();
            ensure!(
                bytes <= remaining.min(1 << 30),
                "E_PACKAGE_INTEGRITY: file limit {path}"
            );
            remaining -= bytes;
            let mut digest = blake3::Hasher::new();
            let mut file = File::open(entry.path())
                .with_context(|| format!("E_PACKAGE_INTEGRITY: open {path}"))?
                .take(bytes + 1);
            digest
                .update_reader(&mut file)
                .with_context(|| format!("E_PACKAGE_INTEGRITY: hash {path}"))?;
            ensure!(file.limit() == 1, "E_PACKAGE_INTEGRITY: changed {path}");
            entries.insert(
                path.clone(),
                Entry {
                    path,
                    bytes,
                    blake3: digest.finalize().to_hex().to_string(),
                },
            );
        }
    }
    for required in [
        exe.as_str(),
        "Content/ronin.toml",
        "Content/scripts/game.js",
        "Content/assets/manifest.json",
    ]
    .into_iter()
    .chain(NOTICES)
    {
        ensure!(
            entries.contains_key(required),
            "E_PACKAGE_MISSING: {required}"
        );
    }
    ensure!(
        entries.keys().any(|p| readme(p)),
        "E_PACKAGE_MISSING: LEIA-ME.txt"
    );
    Ok(entries)
}

fn content(dir: &Path, header: &Manifest) -> Result<Project> {
    let project =
        load_runtime(&dir.join("Content")).context("E_PACKAGE_INTEGRITY: invalid project")?;
    ensure!(
        project.id == header.project_id && project.language == "javascript",
        "E_PACKAGE_INTEGRITY: project or language mismatch"
    );
    let mut assets = BTreeSet::new();
    for spec in project.manifest.values() {
        for path in [&spec.glb, &spec.manifest] {
            ensure!(
                path.starts_with("assets/runtime/"),
                "E_PACKAGE_INTEGRITY: asset outside runtime {path}"
            );
            assets.insert(path.as_str());
        }
    }
    for entry in &header.files {
        if let Some(path) = entry.path.strip_prefix("Content/") {
            ensure!(
                matches!(path, "ronin.toml" | SCRIPT | "assets/manifest.json")
                    || assets.contains(path)
                    || path.starts_with("scenes/") && path.ends_with(".scene.json")
                    || path.starts_with("prefabs/") && path.ends_with(".prefab.json")
                    || path.starts_with("input/") && path.ends_with(".json"),
                "E_PACKAGE_INTEGRITY: unexpected content {path}"
            );
        }
    }
    Ok(project)
}

fn checksum(manifest: &[u8]) -> String {
    format!("{}  {MANIFEST}\n", hash(manifest))
}

// The builder owns a private staging directory. Replace the checksum last,
// so an interrupted pair is never silently accepted as a complete update.
fn write_control(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let tmp = dir.join(format!(".{name}.tmp"));
    let mut file = File::create_new(&tmp)?;
    let result = (|| -> Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, dir.join(name))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.with_context(|| format!("E_PACKAGE_INTEGRITY: write {name}"))
}

fn directory(dir: &Path) -> Result<()> {
    ensure!(
        inspect(dir, "package")?.is_dir(),
        "E_PACKAGE_INTEGRITY: expected package directory"
    );
    Ok(())
}

/// Seal every runtime file, executable and notice in a private staging folder.
/// Neither absolute paths nor timestamps are included, so moving a game or
/// changing its release version does not change its logical save identity.
pub fn seal(dir: &Path, project_id: &str, game_version: &str) -> Result<Value> {
    directory(dir)?;
    let header = Manifest {
        schema_version: 1,
        project_id: project_id.into(),
        game_version: game_version.into(),
        engine_version: ENGINE.into(),
        os: OS.into(),
        arch: ARCH.into(),
        files: inventory(dir)?.into_values().collect(),
    };
    check_header(&header)?;
    content(dir, &header)?;
    let mut bytes = serde_json::to_vec_pretty(&header)?;
    bytes.push(b'\n');
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "E_PACKAGE_INTEGRITY: manifest too large"
    );
    write_control(dir, MANIFEST, &bytes)?;
    write_control(dir, CHECKSUMS, checksum(&bytes).as_bytes())?;
    Ok(serde_json::to_value(header)?)
}

/// Verify before loading any code. Return the prepared project as well to
/// avoid a second asset decode at player startup.
pub fn open(dir: &Path) -> Result<(Value, Project)> {
    directory(dir)?;
    let bytes = read_control(dir, MANIFEST, LIMIT)?;
    ensure!(
        read_control(dir, CHECKSUMS, 256)? == checksum(&bytes).as_bytes(),
        "E_PACKAGE_INTEGRITY: {MANIFEST} checksum"
    );
    let header: Manifest =
        serde_json::from_slice(&bytes).context("E_PACKAGE_INTEGRITY: malformed manifest")?;
    check_header(&header)?;
    let mut actual = inventory(dir)?;
    let mut previous = "";
    for expected in &header.files {
        let path = expected.path.as_str();
        check_path(path).context("E_PACKAGE_INTEGRITY: invalid manifest path")?;
        ensure!(
            path > previous,
            "E_PACKAGE_INTEGRITY: duplicate or unordered file {path}"
        );
        previous = path;
        let found = actual
            .remove(path)
            .with_context(|| format!("E_PACKAGE_MISSING: {path}"))?;
        ensure!(found == *expected, "E_PACKAGE_INTEGRITY: mismatch {path}");
    }
    if let Some(path) = actual.keys().next() {
        anyhow::bail!("E_PACKAGE_INTEGRITY: undeclared file {path}");
    }
    let project = content(dir, &header)?;
    Ok((serde_json::to_value(header)?, project))
}

pub fn verify(dir: &Path) -> Result<Value> {
    open(dir).map(|(manifest, _)| manifest)
}
