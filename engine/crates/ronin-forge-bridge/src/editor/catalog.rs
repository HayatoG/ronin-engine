//! Filesystem boundary for a stable game project or a private stage. Check
//! every descendant before reading. All writes use Forge's verified rename.
use super::{Source, forge, publish};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const INDEX: &str = "assets/manifest.json";
const DOCUMENT_LIMIT: usize = 16 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    schema_version: u32,
    assets: Vec<Entry>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    id: String,
    pub source: String,
    pub source_hash: String,
    pub profile: String,
    pub(super) license: String,
    pub glb: String,
    pub manifest: String,
}

impl Entry {
    pub fn recipe(&self) -> bool {
        self.source.ends_with(".forge.json")
    }

    fn files(&self) -> [&str; 3] {
        [&self.source, &self.glb, &self.manifest]
    }
}

fn id_ok(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
        "E_ID: invalid asset ID"
    );
    Ok(())
}

fn local(root: &Path, relative: &str, create: bool) -> Result<PathBuf> {
    ensure!(
        relative.starts_with("assets/")
            && !relative.contains([':', '\\'])
            && !relative.chars().any(char::is_control)
            && relative
                .split('/')
                .all(|p| !p.is_empty() && !p.ends_with(['.', ' '])),
        "E_PATH: invalid asset path {relative:?}"
    );
    let path = root.join(relative);
    let mut current = root.to_path_buf();
    for component in relative.split('/') {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                ensure!(
                    !metadata.is_symlink(),
                    "E_PATH: symbolic link in {relative}"
                );
                if current == path {
                    ensure!(!create, "E_DESTINATION_EXISTS: {relative}");
                    ensure!(metadata.is_file(), "E_PATH: expected a file at {relative}");
                } else {
                    ensure!(
                        metadata.is_dir(),
                        "E_PATH: expected directory in {relative}"
                    );
                }
            }
            Err(e) if create && e.kind() == ErrorKind::NotFound => break,
            Err(e) => return Err(e).with_context(|| format!("E_PATH: {relative}")),
        }
    }
    Ok(path)
}

impl Catalog {
    pub fn open(root: &Path) -> Result<Self> {
        let absolute = std::path::absolute(root)?;
        for dir in absolute.ancestors() {
            // The OS supplies these two aliases for the system temp directory.
            #[cfg(target_os = "macos")]
            if dir == Path::new("/var") || dir == Path::new("/tmp") {
                continue;
            }
            ensure!(
                fs::symlink_metadata(dir)?.is_dir(),
                "E_PATH: expected physical project directory"
            );
        }
        let index = local(root, INDEX, false)?;
        ensure!(
            index.metadata()?.len() <= DOCUMENT_LIMIT as u64,
            "E_LIMIT: asset inventory"
        );
        let catalog: Self = serde_json::from_value(forge::json_input(&index)?)
            .context("E_CONTRACT: invalid asset inventory")?;
        ensure!(catalog.schema_version == 1, "E_VERSION: asset inventory");
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::from([INDEX.to_owned()]);
        for entry in &catalog.assets {
            id_ok(&entry.id)?;
            ensure!(ids.insert(&entry.id), "E_ID: duplicate asset {}", entry.id);
            ensure!(
                entry.recipe() || entry.source.ends_with(".glb"),
                "E_FORMAT: asset source"
            );
            ensure!(
                entry.glb.ends_with(".glb") && entry.manifest.ends_with(".json"),
                "E_FORMAT: runtime files"
            );
            ensure!(!entry.license.trim().is_empty(), "E_LICENSE: {}", entry.id);
            for path in entry.files() {
                ensure!(
                    paths.insert(path.to_lowercase()),
                    "E_CONFLICT: shared asset file {path}"
                );
            }
        }
        Ok(catalog)
    }

    pub fn load(&self, root: &Path, id: &str, expected: Option<&str>) -> Result<(&Entry, Source)> {
        id_ok(id)?;
        let entry = self
            .assets
            .iter()
            .find(|a| a.id == id)
            .with_context(|| format!("E_REFERENCE: unknown asset {id}"))?;
        let read = |file| forge::read_limited(&local(root, file, false)?);
        let bytes = read(&entry.source)?;
        ensure!(
            forge::hash(&bytes) == entry.source_hash,
            "E_INTEGRITY: source hash for {id}"
        );
        let source = Source::prepare(entry, bytes)?;
        if let Some(expected) = expected {
            ensure!(
                source.revision == expected,
                "E_REVISION_CONFLICT: refresh asset {id}"
            );
        }
        let manifest = read(&entry.manifest)?;
        #[derive(Deserialize)]
        struct Profile<'a> {
            profile: &'a str,
        }
        ensure!(
            serde_json::from_slice::<Profile>(&manifest)?.profile == entry.profile,
            "E_PROFILE: {id}"
        );
        let bundle = ronin_asset_io::load(&read(&entry.glb)?, &manifest)?;
        ensure!(
            crate::same_content(&source.bundle, &bundle),
            "E_INTEGRITY: stale runtime pair for {id}"
        );
        Ok((entry, source))
    }

    pub fn new_entry(&self, root: &Path, id: &str, base: Option<&Entry>) -> Result<Entry> {
        id_ok(id)?;
        ensure!(
            !self
                .assets
                .iter()
                .any(|entry| entry.id.eq_ignore_ascii_case(id)),
            "E_DESTINATION_EXISTS: asset {id}"
        );
        let extension = if base.is_none_or(Entry::recipe) {
            "forge.json"
        } else {
            "glb"
        };
        let entry = Entry {
            id: id.into(),
            source: format!("assets/source/{id}.{extension}"),
            source_hash: String::new(),
            profile: base.map_or("game-static", |e| &e.profile).into(),
            license: base.map_or("LicenseRef-Ronin-Local", |e| &e.license).into(),
            glb: format!("assets/runtime/{id}/model.glb"),
            manifest: format!("assets/runtime/{id}/model.ronin.json"),
        };
        for path in entry.files() {
            local(root, path, true)?;
            ensure!(
                !self
                    .assets
                    .iter()
                    .flat_map(Entry::files)
                    .any(|old| old.eq_ignore_ascii_case(path)),
                "E_CONFLICT: file already bound to an asset"
            );
        }
        Ok(entry)
    }

    pub fn store(
        &mut self,
        root: &Path,
        entry: Entry,
        create: bool,
        files: [&[u8]; 3],
    ) -> Result<()> {
        let paths = entry
            .files()
            .map(|file| local(root, file, create))
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        let index = local(root, INDEX, false)?;
        if create {
            self.assets.push(entry);
        } else {
            let row = self
                .assets
                .iter_mut()
                .find(|e| e.id == entry.id)
                .context("E_REFERENCE: asset")?;
            *row = entry;
        }
        let inventory = serde_json::to_vec_pretty(self)?;
        ensure!(
            inventory.len() <= DOCUMENT_LIMIT,
            "E_LIMIT: asset inventory"
        );
        for (path, bytes) in paths.iter().zip(files) {
            publish(path, bytes, !create)?;
        }
        publish(&index, &inventory, true)
    }
}
