//! All untrusted document paths, including paths from persistent history,
//! pass through the same allow list before a file is touched.
use super::{Change, Index, hash};
use anyhow::{Context, Result, bail, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeSet,
    fs::{self, File, Metadata},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const ROOTS: [&str; 7] = [
    "assets", "scenes", "prefabs", "scripts", "src", "input", "tests",
];
const FILE_LIMIT: u64 = 256 << 20;
const RECORD_LIMIT: u64 = 32 << 20;

pub(super) fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.is_file() || meta.is_dir(),
                "E_PATH: symbolic link or special file {}",
                path.display()
            );
            Ok(Some(meta))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn sync(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

pub(super) fn directory(path: &Path) -> Result<()> {
    if let Some(meta) = metadata(path)? {
        ensure!(meta.is_dir(), "E_PATH: not a directory {}", path.display());
    } else {
        match fs::create_dir(path) {
            Ok(()) => sync(path.parent().context("E_PATH: parent")?)?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => ensure!(
                metadata(path)?.is_some_and(|m| m.is_dir()),
                "E_PATH: concurrent directory change"
            ),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn component(s: &str) -> bool {
    !s.is_empty()
        && !s.ends_with([' ', '.'])
        && !s.contains([':', '\\'])
        && !s.chars().any(char::is_control)
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            ".ronin" | ".git" | "dist" | "node_modules" | "target"
        )
}

fn allowed(relative: &str, is_file: bool) -> Result<()> {
    if relative == "ronin.toml" && is_file {
        return Ok(());
    }
    let parts: Vec<_> = relative.split('/').collect();
    ensure!(
        parts.len() <= 32
            && (!is_file || parts.len() > 1)
            && ROOTS.contains(&parts[0])
            && parts.iter().all(|p| component(p)),
        "E_PATH: invalid project path {relative:?}"
    );
    Ok(())
}

/// Check every existing ancestor independently. No directory traversal is
/// permitted through a symlink, even when it points back into the project.
fn resolve(root: &Path, relative: &str, create: bool) -> Result<PathBuf> {
    allowed(relative, true)?;
    let mut path = root.to_owned();
    let mut parts = relative.split('/').peekable();
    while let Some(name) = parts.next() {
        path.push(name);
        if parts.peek().is_some() {
            if create {
                directory(&path)?;
            } else if let Some(meta) = metadata(&path)? {
                ensure!(meta.is_dir(), "E_PATH: {relative}");
            }
        } else if let Some(meta) = metadata(&path)? {
            ensure!(meta.is_file(), "E_PATH: not a regular file {relative}");
        }
    }
    Ok(path)
}

fn transfer(path: &Path, mut dest: Option<&mut File>) -> Result<String> {
    let mut source = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0; 64 << 10];
    let mut bytes = 0;
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        ensure!(bytes <= FILE_LIMIT, "E_LIMIT: journal file size");
        hasher.update(&buffer[..n]);
        if let Some(file) = &mut dest {
            file.write_all(&buffer[..n])?;
        }
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Snapshot once, optionally copying into a new private directory without
/// links or shared writable inodes. Empty source directories remain usable.
pub(super) fn snapshot(root: &Path, copy: Option<&Path>) -> Result<Index> {
    ensure!(
        metadata(root)?.is_some_and(|m| m.is_dir()),
        "E_PATH: expected directory"
    );
    let mut files = Index::new();
    let mut pending = vec!["ronin.toml".to_owned()];
    pending.extend(ROOTS.into_iter().map(String::from));
    let mut count = 0;
    let mut total = 0;
    while let Some(name) = pending.pop() {
        let source = root.join(&name);
        let Some(meta) = metadata(&source)? else {
            ensure!(ROOTS.contains(&name.as_str()), "E_CONFLICT: missing {name}");
            continue;
        };
        allowed(&name, meta.is_file())?;
        if meta.is_dir() {
            if let Some(target) = copy {
                fs::create_dir(target.join(&name))?;
            }
            for item in fs::read_dir(source)? {
                count += 1;
                ensure!(count <= 16_384, "E_LIMIT: project entries");
                let item = item?;
                let child = item
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("E_PATH: non-UTF-8 file"))?;
                if !component(&child) {
                    if matches!(
                        child.to_ascii_lowercase().as_str(),
                        ".ronin" | ".git" | "dist" | "node_modules" | "target"
                    ) {
                        continue;
                    }
                    bail!("E_PATH: invalid component {child:?}");
                }
                pending.push(format!("{name}/{child}"));
            }
        } else {
            ensure!(meta.len() <= FILE_LIMIT, "E_LIMIT: {name}");
            total += meta.len();
            ensure!(total <= 1 << 30, "E_LIMIT: project bytes");
            let mut out = copy.map(|d| File::create_new(d.join(&name))).transpose()?;
            files.insert(name, transfer(&source, out.as_mut())?);
        }
    }
    Ok(files)
}

fn persist(file: NamedTempFile, path: &Path) -> Result<()> {
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    sync(path.parent().context("E_PATH: parent")?)
}

pub(super) fn write_record(path: &Path, record: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(record)?;
    ensure!(data.len() as u64 <= RECORD_LIMIT, "E_LIMIT: journal record");
    if let Some(existing) = metadata(path)? {
        ensure!(existing.is_file(), "E_PATH: journal record");
    }
    let mut temp = NamedTempFile::new_in(path.parent().context("E_PATH: parent")?)?;
    writeln!(temp, "{}", hash(&data))?;
    temp.write_all(&data)?;
    persist(temp, path)
}

pub(super) fn read_record<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let Some(meta) = metadata(path)? else {
        return Ok(None);
    };
    ensure!(
        meta.is_file() && meta.len() <= RECORD_LIMIT + 65,
        "E_JOURNAL: invalid record"
    );
    let mut bytes = vec![];
    File::open(path)?
        .take(RECORD_LIMIT + 66)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() >= 65 && bytes[64] == b'\n' && hash(&bytes[65..]).as_bytes() == &bytes[..64],
        "E_JOURNAL: damaged record {}",
        path.display()
    );
    Ok(Some(
        serde_json::from_slice(&bytes[65..]).context("E_JOURNAL: invalid document")?,
    ))
}

fn object(objects: &Path, key: &str) -> Result<PathBuf> {
    ensure!(
        key.len() == 64
            && key
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "E_JOURNAL: invalid object name"
    );
    Ok(objects.join(key))
}

/// Both directions are durable before the first visible edit.
pub(super) fn archive(
    root: &Path,
    stage: &Path,
    objects: &Path,
    changes: &[Change],
) -> Result<Vec<String>> {
    let mut dirs = BTreeSet::new();
    let mut archived = BTreeSet::new();
    for change in changes {
        let name = &change.path;
        allowed(name, true)?;
        let mut dir = String::new();
        for part in name.split('/').take(name.matches('/').count()) {
            if !dir.is_empty() {
                dir.push('/');
            }
            dir.push_str(part);
            if let Some(meta) = metadata(&root.join(&dir))? {
                ensure!(meta.is_dir(), "E_PATH: file cannot become directory {dir}");
            } else {
                dirs.insert(dir.clone());
            }
        }
        for (tree, key) in [(root, &change.before), (stage, &change.after)] {
            let Some(key) = key else {
                continue;
            };
            if !archived.insert(key) {
                continue;
            }
            let dest = object(objects, key)?;
            if metadata(&dest)?.is_some() {
                ensure!(
                    transfer(&dest, None)? == *key,
                    "E_JOURNAL: damaged object {key}"
                );
            } else {
                let mut temp = NamedTempFile::new_in(objects)?;
                ensure!(
                    transfer(&resolve(tree, name, false)?, Some(temp.as_file_mut()))? == *key,
                    "E_CONFLICT: {name} changed during preparation"
                );
                persist(temp, &dest)?;
            }
        }
    }
    Ok(dirs.into_iter().collect())
}

pub(super) fn apply(
    root: &Path,
    objects: &Path,
    changes: &[Change],
    recover: bool,
    after_write: impl Fn(usize) -> Result<()>,
) -> Result<()> {
    for (i, change) in changes.iter().enumerate() {
        let path = resolve(root, &change.path, false)?;
        let current = metadata(&path)?
            .map(|_| transfer(&path, None))
            .transpose()?;
        if recover && current == change.after {
            continue;
        }
        ensure!(
            current == change.before,
            "E_CONFLICT: {} changed externally",
            change.path
        );
        if let Some(key) = &change.after {
            let source = object(objects, key)?;
            ensure!(
                metadata(&source)?.is_some_and(|m| m.is_file()),
                "E_JOURNAL: missing object"
            );
            // Keep unfinished temporary files outside the visible source tree.
            let mut temp = NamedTempFile::new_in(objects)?;
            ensure!(
                transfer(&source, Some(temp.as_file_mut()))? == *key,
                "E_JOURNAL: object checksum"
            );
            persist(temp, &resolve(root, &change.path, true)?)?;
        } else {
            fs::remove_file(&path)?;
            sync(path.parent().context("E_PATH: parent")?)?;
        }
        after_write(i)?;
    }
    Ok(())
}

pub(super) fn remove_new_dirs(root: &Path, dirs: &[String]) -> Result<()> {
    for dir in dirs.iter().rev() {
        allowed(dir, false)?;
        let probe = resolve(root, &format!("{dir}/probe"), false)?;
        let path = probe.parent().context("E_PATH: directory")?;
        if metadata(path)?.is_some() && fs::read_dir(path)?.next().is_none() {
            fs::remove_dir(path)?;
            sync(path.parent().context("E_PATH: parent")?)?;
        }
    }
    Ok(())
}
