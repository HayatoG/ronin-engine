use super::*;
use anyhow::{Context, ensure};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::PathBuf,
};
use tempfile::TempDir;

// Darwin <sys/fcntl.h>. Keep every component symlink-free during open too,
// including if a project changes between directory enumeration and copying.
const O_NOFOLLOW_ANY: i32 = 0x20000000;
const O_NONBLOCK: i32 = 0x00000004;
pub(crate) const TOTAL: u64 = 256 << 20;
pub(crate) const FILES: usize = 4096;
const DOCUMENT: u64 = 16 << 20;
pub const PROBE: &str = ".ronin-child";
pub const BLOCKED: &str = ".ronin-denied";

pub struct Snapshot {
    _dir: TempDir,
    pub root: PathBuf,
    pub files: usize,
    pub paths: BTreeSet<String>,
    pub bytes: u64,
}

struct Stage<'a> {
    from: &'a Path,
    to: &'a Path,
    visited: usize,
    copied: BTreeSet<String>,
    bytes: u64,
}

fn safe(path: &str) -> Result<()> {
    ensure!(
        !path.contains([':', '\\'])
            && !path.chars().any(char::is_control)
            && path.split('/').all(|part| !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with(['.', ' '])),
        "E_SANDBOX_PATH: expected a visible project-relative path"
    );
    Ok(())
}

impl Stage<'_> {
    fn copy(&mut self, path: &str, limit: u64) -> Result<()> {
        safe(path)?;
        if !self.copied.insert(path.to_owned()) {
            return Ok(());
        }
        ensure!(self.copied.len() <= FILES, "E_SANDBOX_LIMIT: project files");
        let source = fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NOFOLLOW_ANY | O_NONBLOCK)
            .open(self.from.join(path))
            .with_context(|| format!("E_SANDBOX_PATH: {path}"))?;
        let meta = source.metadata()?;
        ensure!(
            meta.is_file() && meta.nlink() == 1,
            "E_SANDBOX_PATH: expected unlinked regular file {path}"
        );
        let limit = limit.min(TOTAL - self.bytes);
        ensure!(meta.len() <= limit, "E_SANDBOX_LIMIT: {path}");
        let dest = self.to.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        let mut output = fs::File::create_new(dest)?;
        let size = io::copy(&mut source.take(limit + 1), &mut output)?;
        ensure!(
            size <= limit && size == meta.len(),
            "E_SANDBOX_LIMIT: file changed {path}"
        );
        self.bytes += size;
        Ok(())
    }
    fn tree(&mut self, path: &str, endings: &[&str], depth: usize) -> Result<()> {
        ensure!(depth <= 16, "E_SANDBOX_LIMIT: folder depth");
        let dir = self.from.join(path);
        let meta = match fs::symlink_metadata(&dir) {
            Err(e) if depth == 1 && e.kind() == io::ErrorKind::NotFound => return Ok(()),
            m => m?,
        };
        ensure!(meta.is_dir(), "E_SANDBOX_PATH: expected directory {path}");
        for entry in fs::read_dir(dir)? {
            self.visited += 1;
            ensure!(self.visited <= 4096, "E_SANDBOX_LIMIT: directory entries");
            let entry = entry?;
            let kind = entry.file_type()?;
            ensure!(
                !kind.is_symlink(),
                "E_SANDBOX_PATH: symbolic link in {path}"
            );
            let name = entry.file_name();
            let name = name
                .to_str()
                .context("E_SANDBOX_PATH: non-UTF-8 component")?;
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let relative = format!("{path}/{name}");
            safe(&relative)?;
            if kind.is_dir() {
                self.tree(&relative, endings, depth + 1)?;
            } else if endings.iter().any(|suffix| name.ends_with(suffix)) {
                self.copy(&relative, DOCUMENT)?;
            }
        }
        Ok(())
    }
    fn assets(&mut self) -> Result<()> {
        const INVENTORY: &str = "assets/manifest.json";
        self.copy(INVENTORY, 2 << 20)?;
        #[derive(serde::Deserialize)]
        struct Pair {
            glb: String,
            manifest: String,
        }
        #[derive(serde::Deserialize)]
        struct Inventory {
            assets: Vec<Pair>,
        }
        // Read only the inventory of the private copy. All GLB decoding, VM
        // loading and scene evaluation takes place in the confined process.
        let inventory: Inventory =
            serde_json::from_reader(io::BufReader::new(fs::File::open(self.to.join(INVENTORY))?))
                .context("E_SANDBOX_PATH: asset inventory")?;
        for pair in inventory.assets {
            for (path, suffix) in [(pair.glb, ".glb"), (pair.manifest, ".json")] {
                ensure!(
                    path.starts_with("assets/")
                        && !path.starts_with("assets/source/")
                        && path.ends_with(suffix),
                    "E_SANDBOX_PATH: runtime asset pair outside inventory directory"
                );
                self.copy(&path, TOTAL)?;
            }
        }
        Ok(())
    }
}

impl Snapshot {
    pub fn new(root: &Path, scenario: &str) -> Result<Self> {
        ensure!(
            (1..=128).contains(&scenario.len())
                && scenario
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
            "E_SANDBOX_PATH: invalid scenario identifier"
        );
        ensure!(
            fs::symlink_metadata(root)?.is_dir(),
            "E_SANDBOX_PATH: project root must be a real directory"
        );
        let base = root.canonicalize()?;
        let dir = tempfile::Builder::new()
            .prefix("ronin-sim-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let private = dir.path().canonicalize()?;
        let project = private.join("project");
        fs::create_dir(&project)?;
        fs::write(private.join(BLOCKED), b"outside")?;
        fs::write(project.join(PROBE), b"inside")?;
        let mut stage = Stage {
            from: &base,
            to: &project,
            visited: 0,
            copied: BTreeSet::new(),
            bytes: 0,
        };
        stage.copy("ronin.toml", 1 << 20)?;
        stage.copy(&format!("tests/{scenario}.json"), 2 << 20)?;
        stage
            .copy("scripts/game.json", 4 << 20)
            .context("E_SCRIPT_STALE: expected compiled scripts/game.json")?;
        for (path, endings) in [
            ("src", &[".ts", ".rs"][..]),
            ("scenes", &[".scene.json"][..]),
            ("prefabs", &[".prefab.json"][..]),
            ("input", &[".json"][..]),
        ] {
            stage.tree(path, endings, 1)?;
        }
        stage.assets()?;
        let (paths, bytes) = (stage.copied, stage.bytes);
        Ok(Self {
            _dir: dir,
            root: project,
            files: paths.len(),
            paths,
            bytes,
        })
    }
}
