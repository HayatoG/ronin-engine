//! Load one self-contained project into a candidate, without executing game
//! code or publishing any partially prepared assets to the active world.
pub mod distribution;
mod format;
pub use format::SceneRoute;
pub mod presentation;

use anyhow::{Context, Result, bail, ensure};
use format::{AssetManifest, ProjectFile};
pub use format::{AssetSpec, schemas};
use ronin_assets::{AssetSource, PreparedAsset, runtime::RuntimeSource};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io::Read, path::Path};

const DOCUMENT_LIMIT: u64 = 16 << 20;
const ASSET_LIMIT: u64 = 256 << 20;
pub const SDK_MAJOR: u32 = 2;

/// Executable content is separate from the TypeScript toolchain. The source
/// map is optional in installed games.
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub schema_version: u32,
    pub source_hash: String,
    pub sdk_hash: String,
    pub js: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub map: String,
    pub hash: String,
}

impl Program {
    pub fn new(source_hash: String, sdk_hash: String, js: String, map: String) -> Self {
        let seal = hash(js.as_bytes());
        Self {
            schema_version: 1,
            source_hash,
            sdk_hash,
            js,
            map,
            hash: seal,
        }
    }
    pub fn verify(&self) -> Result<()> {
        ensure!(
            self.schema_version == 1
                && !self.js.is_empty()
                && self.js.len() <= 512 * 1024
                && self.map.len() <= 2 * 1024 * 1024
                && self.hash == hash(self.js.as_bytes()),
            "E_SCRIPT_INTEGRITY: invalid bundle"
        );
        Ok(())
    }
}
pub const BUNDLE: &str = "scripts/game.json";

#[derive(Debug, Clone)]
pub struct Project {
    pub routes: BTreeMap<String, SceneRoute>,
    pub root: std::path::PathBuf,
    pub id: String,
    pub title: Option<String>,
    pub presentation: Option<presentation::Presentation>,
    /// Logical ID of the initial scene.
    pub scene: String,
    /// Project-relative path, including the .scene.json suffix.
    pub entry_scene: String,
    pub seed: u64,
    pub tick_hz: u32,
    pub language: String,
    pub script_source_hash: String,
    pub program: Option<std::sync::Arc<Program>>,
    pub sdk_major: u32,
    pub entry: String,
    pub manifest: BTreeMap<String, AssetSpec>,
    pub assets: BTreeMap<String, PreparedAsset>,
    /// Covers configuration, code, scene and prefab documents, input maps,
    /// inventory and sealed runtime pairs at load time.
    pub revision: String,
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        "E_ID: invalid logical ID {id:?}"
    );
    Ok(())
}

fn check_path(path: &str) -> Result<()> {
    // Apply the same portable path syntax on Unix and Windows. An absolute
    // path, URI, drive, UNC path, parent or ambiguous component is invalid.
    ensure!(
        !path.contains([':', '\\'])
            && !path.chars().any(char::is_control)
            && path
                .split('/')
                .all(|c| !c.is_empty() && !c.ends_with(['.', ' '])),
        "E_PATH: invalid project-relative path {path:?}"
    );
    Ok(())
}

/// Resolve a project file on a local, stable checkout. Reject links in any
/// descendant component. Limit both declared length and actual bytes read.
pub fn read_local(root: &Path, relative: &str, limit: u64) -> Result<Vec<u8>> {
    check_path(relative)?;
    let mut path = root.to_owned();
    for component in relative.split('/') {
        path.push(component);
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("E_PATH: cannot inspect {relative}"))?;
        ensure!(!meta.is_symlink(), "E_PATH: symbolic link in {relative}");
    }
    let meta = path.metadata()?;
    ensure!(meta.is_file(), "E_PATH: expected regular file {relative}");
    ensure!(meta.len() <= limit, "E_LIMIT: {relative}");
    let mut bytes = Vec::new();
    fs::File::open(&path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "E_LIMIT: {relative}");
    Ok(bytes)
}

fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

/// Capture a stable set of project-local paths and content hashes once per
/// load, including alternate scenes and any files included by source modules.
/// Asset sources and transient output folders stay outside this traversal.
fn document_hashes(
    root: &Path,
    config: &ProjectFile,
    rule: &[u8],
) -> Result<BTreeMap<String, String>> {
    let entry = &config.project.entry_scene;
    let scene = read_local(root, entry, DOCUMENT_LIMIT)?;
    let mut hashes = BTreeMap::from([
        (config.gameplay.entry.clone(), hash(rule)),
        (entry.clone(), hash(&scene)),
    ]);
    let mut remaining = (64u64 << 20) - rule.len() as u64 - scene.len() as u64;
    let mut visited = 0;
    for (base, suffix) in [
        ("scenes", ".scene.json"),
        ("prefabs", ".prefab.json"),
        ("src", ""),
        ("input", ""),
    ] {
        let mut stack = vec![(base.to_owned(), 1)];
        while let Some((dir, depth)) = stack.pop() {
            ensure!(depth <= 16, "E_LIMIT: project directory depth {dir}");
            let path = root.join(&dir);
            match fs::symlink_metadata(&path) {
                Err(e) if depth == 1 && e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
                Ok(meta) => ensure!(meta.is_dir(), "E_PATH: expected local directory {dir}"),
            }
            for item in fs::read_dir(path)? {
                visited += 1;
                ensure!(visited <= 4096, "E_LIMIT: project directory entries");
                let item = item?;
                let name = item
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("E_PATH: non-UTF-8 filename in {dir}"))?;
                let relative = format!("{dir}/{name}");
                check_path(&relative)?;
                let kind = item.file_type()?;
                ensure!(!kind.is_symlink(), "E_PATH: symbolic link in {relative}");
                if kind.is_file() && name == ".DS_Store" {
                    // Finder metadata is not part of the saved game's identity.
                    continue;
                }
                if kind.is_dir() {
                    stack.push((relative, depth + 1));
                } else if name.ends_with(suffix) && !hashes.contains_key(&relative) {
                    let bytes = read_local(root, &relative, DOCUMENT_LIMIT.min(remaining))?;
                    remaining -= bytes.len() as u64;
                    hashes.insert(relative, hash(&bytes));
                }
            }
        }
    }
    Ok(hashes)
}

impl AssetSpec {
    fn validate(&self) -> Result<()> {
        check_id(&self.id)?;
        check_path(&self.source)?;
        check_path(&self.glb)?;
        check_path(&self.manifest)?;
        ensure!(
            self.source.ends_with(".forge.json") || self.source.ends_with(".glb"),
            "E_FORMAT: unsupported asset source {}",
            self.source
        );
        ensure!(
            self.glb.ends_with(".glb") && self.manifest.ends_with(".json"),
            "E_FORMAT: invalid GLB/manifest paths for {}",
            self.id
        );
        ensure!(
            matches!(self.profile.as_str(), "game-static" | "game-character"),
            "E_PROFILE: unsupported profile {}",
            self.profile
        );
        ensure!(!self.license.trim().is_empty(), "E_LICENSE: {}", self.id);
        ensure!(
            self.source_hash.len() == 64
                && self
                    .source_hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "E_INTEGRITY: malformed source_hash for {}",
            self.id
        );
        Ok(())
    }

    /// Verify the authoring file, which can be omitted from a distribution.
    pub fn verify_source(&self, root: &Path) -> Result<()> {
        let bytes = read_local(root, &self.source, ASSET_LIMIT)?;
        ensure!(
            self.source_hash == hash(&bytes),
            "E_INTEGRITY: source hash mismatch for {} ({})",
            self.id,
            self.source
        );
        Ok(())
    }

    fn prepare(&self, root: &Path) -> Result<(PreparedAsset, String)> {
        // The runtime reader verifies the sidecar's own seal, its GLB hash,
        // IDs, profile compatibility and revision before returning a bundle.
        #[derive(Deserialize)]
        struct Sidecar<'a> {
            profile: &'a str,
            integrity: &'a str,
        }
        let manifest = read_local(root, &self.manifest, ASSET_LIMIT)?;
        let sidecar: Sidecar<'_> = serde_json::from_slice(&manifest)
            .with_context(|| format!("E_MANIFEST: {}", self.manifest))?;
        ensure!(
            sidecar.profile == self.profile,
            "E_PROFILE: manifest mismatch for {}",
            self.id
        );
        let glb = read_local(root, &self.glb, ASSET_LIMIT)?;
        if self.glb == self.source {
            ensure!(
                self.source_hash == hash(&glb),
                "E_INTEGRITY: baked source hash mismatch for {}",
                self.id
            );
        }
        let asset = RuntimeSource {
            glb: &glb,
            manifest: &manifest,
        }
        .prepare(self.id.clone().into())
        .map_err(|e| anyhow::anyhow!("{e:#} (asset {})", self.id))?;
        Ok((asset, sidecar.integrity.to_owned()))
    }
}

/// Development load. Verify every editable source before using baked assets.
pub fn load(root: &Path) -> Result<Project> {
    open_project(root, true, None)
}

/// Player load. The editable assets can be absent. The rule, initial scene and
/// every runtime pair remain mandatory and use the same validation as load().
pub fn load_runtime(root: &Path) -> Result<Project> {
    open_project(root, false, None)
}

/// Validate an existing save against this exact runtime snapshot. Only saves
/// may use the original bundled assets' pre-licensing revision. A successful
/// load always returns the current project, including its actual revision.
pub fn load_for_save(root: &Path, saved_revision: &str) -> Result<Project> {
    open_project(root, false, Some(saved_revision))
}

fn open_project(
    root: &Path,
    verify_sources: bool,
    saved_revision: Option<&str>,
) -> Result<Project> {
    let bytes = read_local(root, "ronin.toml", 1 << 20)?;
    let config: ProjectFile =
        toml::from_str(std::str::from_utf8(&bytes)?).context("E_PROJECT: invalid ronin.toml")?;
    let header = &config.project;
    let gameplay = &config.gameplay;
    ensure!(
        header.schema_version == 1,
        "E_VERSION: project {}",
        header.schema_version
    );
    ensure!(
        (1..=SDK_MAJOR).contains(&gameplay.sdk_major),
        "E_SDK: project requires SDK {}, installed {SDK_MAJOR}",
        gameplay.sdk_major
    );
    ensure!(config.simulation.tick_hz == 60, "E_TICK_HZ: expected 60 Hz");
    check_id(&header.id)?;
    if let Some(title) = &header.title {
        ensure!(
            !title.trim().is_empty()
                && title.chars().count() <= 64
                && !title.chars().any(char::is_control),
            "E_TITLE: expected 1..64 characters without control characters"
        );
    }
    if let Some(hud) = &config.presentation {
        hud.validate()?;
    }
    let scene = header
        .entry_scene
        .rsplit('/')
        .next()
        .and_then(|s| s.strip_suffix(".scene.json"))
        .context("E_SCENE: expected .scene.json")?;
    check_id(scene)?;
    ensure!(config.routes.len() <= 256, "E_LIMIT: scene routes");
    for (action, route) in &config.routes {
        check_id(action)?;
        check_id(&route.from)?;
        check_id(&route.to)?;
        ensure!(
            route.spawn.iter().all(|v| v.is_finite() && v.abs() <= 1e6),
            "E_ROUTE: invalid spawn for {action}"
        );
    }
    let mut reachable = std::collections::BTreeSet::from([scene]);
    loop {
        let before = reachable.len();
        for route in config.routes.values() {
            if reachable.contains(route.from.as_str()) {
                reachable.insert(&route.to);
            }
        }
        if reachable.len() == before {
            break;
        }
    }
    ensure!(
        config
            .routes
            .values()
            .all(|r| reachable.contains(r.from.as_str())),
        "E_ROUTE: scene unreachable from entry"
    );
    let extension = match gameplay.language.as_str() {
        "rust" => ".rs",
        "typescript" => ".ts",
        "javascript" if !verify_sources => {
            ensure!(
                gameplay.entry == distribution::SCRIPT,
                "E_ENTRY: expected {}",
                distribution::SCRIPT
            );
            ".js"
        }
        other => bail!("E_LANGUAGE: unsupported language {other}"),
    };
    ensure!(
        gameplay.entry.ends_with(extension),
        "E_ENTRY: expected {extension}"
    );
    let packaged = gameplay.language == "javascript";
    let rule = read_local(
        root,
        &gameplay.entry,
        if packaged { 512 << 10 } else { DOCUMENT_LIMIT },
    )?;
    ensure!(
        !std::str::from_utf8(&rule)
            .context("E_ENTRY: invalid UTF-8")?
            .trim()
            .is_empty(),
        "E_ENTRY: empty rule"
    );
    let documents = document_hashes(root, &config, &rule)?;
    ensure!(
        config.assets.manifest.ends_with(".json"),
        "E_FORMAT: asset manifest"
    );
    let inventory: AssetManifest =
        serde_json::from_slice(&read_local(root, &config.assets.manifest, DOCUMENT_LIMIT)?)
            .context("E_MANIFEST: invalid project asset inventory")?;
    ensure!(
        inventory.schema_version == 1,
        "E_VERSION: assets {}",
        inventory.schema_version
    );
    let mut manifest = BTreeMap::new();
    for spec in inventory.assets {
        spec.validate()?;
        ensure!(
            !packaged || spec.source == spec.glb,
            "E_INTEGRITY: runtime asset must use the baked GLB for {}",
            spec.id
        );
        ensure!(
            !manifest.contains_key(&spec.id),
            "E_DUPLICATE_ID: {}",
            spec.id
        );
        manifest.insert(spec.id.clone(), spec);
    }
    let mut assets = BTreeMap::new();
    let mut seals = BTreeMap::new();
    for (id, spec) in &manifest {
        if verify_sources {
            spec.verify_source(root)?;
        }
        let (prepared, seal) = spec.prepare(root)?;
        assets.insert(id.clone(), prepared);
        seals.insert(id.clone(), seal);
    }
    let script_source_hash = if packaged {
        hash(&rule)
    } else {
        ronin_core::digest(&(
            &config.gameplay.entry,
            documents
                .iter()
                .filter(|(p, _)| p.starts_with("src/") && p.ends_with(".ts"))
                .collect::<Vec<_>>(),
        ))?
    };
    let program = if packaged {
        // The IIFE embeds the SDK and gameplay code together. Their runtime
        // identity is the sealed script, independent of absent source files.
        let candidate = Program::new(
            script_source_hash.clone(),
            script_source_hash.clone(),
            String::from_utf8(rule)?,
            String::new(),
        );
        candidate.verify()?;
        Some(std::sync::Arc::new(candidate))
    } else if gameplay.language == "typescript" && root.join(BUNDLE).try_exists()? {
        let candidate: Program = serde_json::from_slice(&read_local(root, BUNDLE, 4 << 20)?)?;
        candidate.verify()?;
        if candidate.source_hash == script_source_hash {
            Some(std::sync::Arc::new(candidate))
        } else {
            None
        }
    } else {
        None
    };
    ensure!(
        verify_sources || gameplay.language != "typescript" || program.is_some(),
        "E_SCRIPT_STALE: run ronin check to compile the current sources"
    );
    let identity = program.as_ref().map(|p| &p.hash);
    let revision_of = |inventory: &BTreeMap<String, AssetSpec>| {
        ronin_core::digest(&(&config, &documents, inventory, &seals, identity))
    };
    let revision = revision_of(&manifest)?;
    if let Some(saved) = saved_revision
        && saved != revision
    {
        // The two labels are historical constants. Never infer compatibility
        // from a future package license or normalize a mixed user inventory.
        ensure!(
            !manifest.is_empty() && manifest.values().all(|a| a.license == "MIT OR Apache-2.0"),
            "E_SAVE_CONTENT: incompatible project revision"
        );
        let mut original = manifest.clone();
        for asset in original.values_mut() {
            asset.license = "LicenseRef-Ronin-Local".into();
        }
        ensure!(
            saved == revision_of(&original)?,
            "E_SAVE_CONTENT: incompatible project revision"
        );
    }
    Ok(Project {
        routes: config.routes.clone(),
        root: root.canonicalize()?,
        script_source_hash,
        program,
        id: header.id.clone(),
        title: header.title.clone(),
        presentation: config.presentation,
        scene: scene.to_owned(),
        entry_scene: header.entry_scene.clone(),
        seed: config.simulation.seed,
        tick_hz: config.simulation.tick_hz,
        language: gameplay.language.clone(),
        sdk_major: gameplay.sdk_major,
        entry: gameplay.entry.clone(),
        assets,
        manifest,
        revision,
    })
}
