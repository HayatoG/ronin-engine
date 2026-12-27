use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::Path,
};
use tempfile::TempDir;

const CONFIG: &str = include_str!("../../../tools/ts/tsconfig.json");
const IMPORTS: &str = include_str!("../../../tools/ts/imports.cjs");
const SOURCE_BYTES: u64 = 1 << 20;

pub(super) struct Stage {
    pub dir: TempDir,
    pub sources: BTreeSet<String>,
}

pub(super) fn text(path: &Path, limit: u64) -> Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "E_LIMIT: compiler file too large"
    );
    String::from_utf8(bytes).context("E_SOURCE: expected UTF-8 text")
}

fn component(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with([' ', '.'])
        && !s.contains([':', '\\', '?', '#', '%'])
        && !s.chars().any(char::is_control)
        && !s.eq_ignore_ascii_case("node_modules")
}

impl Stage {
    pub fn new(project: Option<(&Path, &str)>, sdk: &str) -> Result<Self> {
        ensure!(
            !sdk.trim().is_empty() && sdk.len() as u64 <= SOURCE_BYTES,
            "E_SDK: missing or oversized TypeScript SDK"
        );
        let mut stage = Self {
            dir: tempfile::Builder::new().prefix("ronin-ts-").tempdir()?,
            sources: BTreeSet::from(["sdk.ts".into()]),
        };
        fs::write(stage.dir.path().join("sdk.ts"), sdk)?;
        fs::write(stage.dir.path().join("tsconfig.json"), CONFIG)?;
        fs::write(stage.dir.path().join("imports.cjs"), IMPORTS)?;
        if let Some((root, entry)) = project {
            ensure!(
                entry.starts_with("src/")
                    && entry.ends_with(".ts")
                    && !entry.ends_with(".d.ts")
                    && entry.split('/').all(component),
                "E_PATH: expected a local .ts entry under src/"
            );
            stage.collect(root)?;
            ensure!(stage.sources.contains(entry), "E_ENTRY: {entry} missing");
        }
        fs::write(
            stage.dir.path().join("sources.json"),
            serde_json::to_vec(&stage.sources)?,
        )?;
        Ok(stage)
    }

    /// Copy regular source files, never a project configuration, package
    /// manifest, plugin or node_modules. Limit even directories without code.
    fn collect(&mut self, root: &Path) -> Result<()> {
        let mut pending = vec![("src".to_owned(), 1)];
        let mut visited = 0;
        let mut remaining = 8 << 20;
        while let Some((dir, depth)) = pending.pop() {
            ensure!(depth <= 16, "E_LIMIT: source directory depth");
            let real = root.join(&dir);
            ensure!(
                fs::symlink_metadata(&real)
                    .with_context(|| format!("E_PATH: {dir}"))?
                    .is_dir(),
                "E_PATH: expected a local directory {dir}"
            );
            fs::create_dir_all(self.dir.path().join(&dir))?;
            for item in fs::read_dir(&real)? {
                visited += 1;
                ensure!(visited <= 4096, "E_LIMIT: directory entries");
                let item = item?;
                let name = item
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("E_PATH: expected UTF-8 file names"))?;
                let kind = item.file_type()?;
                ensure!(!kind.is_symlink(), "E_PATH: symbolic link in {dir}");
                if !kind.is_dir() && !name.ends_with(".ts") {
                    continue;
                }
                ensure!(component(&name), "E_PATH: unsupported source name {name:?}");
                let path = format!("{dir}/{name}");
                if kind.is_dir() {
                    pending.push((path, depth + 1));
                    continue;
                }
                ensure!(
                    kind.is_file() && !name.ends_with(".d.ts"),
                    "E_PATH: expected TypeScript source {path}"
                );
                ensure!(self.sources.len() <= 256, "E_LIMIT: TypeScript modules");
                let data = text(&item.path(), SOURCE_BYTES.min(remaining))?;
                remaining -= data.len() as u64;
                fs::write(self.dir.path().join(&path), data)?;
                self.sources.insert(path);
            }
        }
        Ok(())
    }
}
