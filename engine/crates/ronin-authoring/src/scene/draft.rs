//! Check a candidate with the regular resolver before replacing any file.
//! A private projection contains only the scene/prefab JSON needed by the
//! resolver. Assets and gameplay code are never copied or executed here.
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
};
use tempfile::{NamedTempFile, TempDir};

const MAX_DOCUMENT: u64 = 8 << 20;
pub(super) struct Draft {
    directory: TempDir,
    relative: String,
    pub(super) scenes: Vec<String>,
}

fn directory(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        meta => {
            ensure!(meta?.is_dir(), "E_PATH: expected a local directory");
            Ok(true)
        }
    }
}

impl Draft {
    pub(super) fn prepare(root: &Path, kind: &str, id: &str, create: bool) -> Result<Self> {
        ensure!(
            !id.trim().is_empty()
                && id.len() <= 256
                && !id.ends_with(['.', ' '])
                && !id.contains(['/', '\\', ':'])
                && !id.chars().any(char::is_control),
            "E_PATH: invalid document ID"
        );
        ensure!(directory(root)?, "E_PATH: missing staging root");
        let relative = format!("{kind}s/{id}.{kind}.json");
        let directory = tempfile::tempdir_in(root)?;
        let mut scenes = vec![];
        let mut remaining = 64 << 20;
        let mut count = 0;
        for (dir, suffix) in [("prefabs", ".prefab.json"), ("scenes", ".scene.json")] {
            fs::create_dir(directory.path().join(dir))?;
            let base = root.join(dir);
            if !self::directory(&base)? {
                continue;
            }
            for file in fs::read_dir(base)? {
                count += 1;
                ensure!(count <= 4096, "E_LIMIT: too many documents");
                let file = file?;
                let name = file
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("E_PATH: invalid filename"))?;
                let Some(key) = name.strip_suffix(suffix) else {
                    continue;
                };
                let path = format!("{dir}/{name}");
                if dir == "scenes" {
                    if kind == "scene" && path != relative {
                        continue;
                    }
                    scenes.push(key.to_owned());
                }
                ensure!(
                    file.file_type()?.is_file(),
                    "E_PATH: not a local file {path}"
                );
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    ensure!(
                        file.metadata()?.nlink() == 1,
                        "E_PATH: linked document {path}"
                    );
                }
                let bytes = ronin_project::read_local(root, &path, MAX_DOCUMENT.min(remaining))?;
                remaining -= bytes.len() as u64;
                fs::write(directory.path().join(&path), bytes)?;
            }
        }
        if create {
            ensure!(
                fs::symlink_metadata(root.join(&relative))
                    .is_err_and(|e| e.kind() == ErrorKind::NotFound),
                "E_ID: existing document {relative}"
            );
        } else {
            ensure!(
                directory.path().join(&relative).is_file(),
                "E_REFERENCE: missing {relative}"
            );
        }
        scenes.sort();
        Ok(Self {
            directory,
            relative,
            scenes,
        })
    }

    pub(super) fn root(&self) -> &Path {
        self.directory.path()
    }

    pub(super) fn read<T: DeserializeOwned>(&self) -> Result<T> {
        Ok(serde_json::from_slice(&fs::read(
            self.root().join(&self.relative),
        )?)?)
    }

    pub(super) fn write(&self, doc: &impl Serialize) -> Result<()> {
        let mut bytes = serde_json::to_vec_pretty(doc)?;
        bytes.push(b'\n');
        ensure!(
            bytes.len() as u64 <= MAX_DOCUMENT,
            "E_LIMIT: scene document"
        );
        Ok(fs::write(self.root().join(&self.relative), bytes)?)
    }

    pub(super) fn publish(self, root: &Path, create: bool) -> Result<String> {
        let path = root.join(&self.relative);
        let parent = path
            .parent()
            .context("E_PATH: missing document directory")?;
        if !directory(parent)? {
            fs::create_dir(parent)?;
        }
        let mut file = NamedTempFile::new_in(parent)?;
        file.write_all(&fs::read(self.root().join(&self.relative))?)?;
        if create {
            file.persist_noclobber(path)?;
        } else {
            file.persist(path)?;
        }
        Ok(self.relative)
    }
}
