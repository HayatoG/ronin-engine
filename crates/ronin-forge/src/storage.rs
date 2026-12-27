//! Local publication. The caller serializes revision changes before using replace.
//! Sources are immutable. Only a digest-verified copy can be shared by projects.
use crate::{hash, read_limited};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

fn io_error(err: io::Error) -> anyhow::Error {
    let code = if err.kind() == ErrorKind::PermissionDenied {
        "E_PERMISSION"
    } else {
        "E_IO"
    };
    anyhow::anyhow!("{code}: {err}")
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(info) => {
            ensure!(
                !info.is_symlink(),
                "E_PERMISSION: symbolic link in storage path"
            );
            Ok(Some(info))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(e)),
    }
}

// Check every existing path component before creating the next. Concurrent
// creators are allowed if the resulting component is a physical directory.
fn destination(path: &Path, create: bool) -> Result<PathBuf> {
    let resolved = std::path::absolute(path).map_err(io_error)?;
    // Darwin exposes its system temp directories through these aliases.
    #[cfg(target_os = "macos")]
    let resolved = if resolved.starts_with("/var") || resolved.starts_with("/tmp") {
        Path::new("/private").join(resolved.strip_prefix("/")?)
    } else {
        resolved
    };
    let mut chain = resolved.ancestors().skip(1).collect::<Vec<_>>();
    while let Some(dir) = chain.pop() {
        if create && metadata(dir)?.is_none() {
            match fs::create_dir(dir) {
                Ok(()) => (),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                Err(e) => return Err(io_error(e)),
            }
        }
        if let Some(info) = metadata(dir)? {
            ensure!(info.is_dir(), "E_IO: expected a directory");
        }
    }
    if let Some(info) = metadata(&resolved)? {
        ensure!(info.is_file(), "E_IO: expected a regular file");
    }
    Ok(resolved)
}

fn install(path: &Path, bytes: &[u8], replace: bool) -> Result<bool> {
    ensure!(
        bytes.len() <= ronin_gltf::MAX_BYTES,
        "E_LIMIT: file exceeds 256 MiB"
    );
    let path = destination(path, true)?;
    if !replace && metadata(&path)?.is_some() {
        return Ok(false);
    }
    let parent = path.parent().context("E_IO: missing parent")?;
    let mut temp = NamedTempFile::new_in(parent).map_err(io_error)?;
    temp.write_all(bytes).map_err(io_error)?;
    temp.as_file().sync_all().map_err(io_error)?;

    // Reopen the same file and read it back in bounded chunks. Reopening by
    // tempfile handle also verifies that the name still designates this file.
    let mut staged = temp
        .reopen()
        .map_err(io_error)?
        .take(bytes.len() as u64 + 1);
    let mut digest = blake3::Hasher::new();
    let size = io::copy(&mut staged, &mut digest).map_err(io_error)?;
    ensure!(
        size == bytes.len() as u64 && digest.finalize().to_hex().as_str() == hash(bytes),
        "E_SOURCE_INTEGRITY: staged bytes differ"
    );

    drop(staged);
    destination(&path, false)?;
    crate::check_cancel()?;
    if replace {
        temp.persist(&path).map_err(|e| io_error(e.error))?;
    } else if let Err(e) = temp.persist_noclobber(&path) {
        if e.error.kind() == ErrorKind::AlreadyExists {
            return Ok(false);
        }
        return Err(io_error(e.error));
    }
    #[cfg(unix)]
    fs::File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(io_error)?;
    Ok(true)
}

/// Publish an already validated payload on the same volume as its destination.
pub fn publish(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    ensure!(
        install(path, bytes, replace)?,
        "E_DESTINATION_EXISTS: choose a new output path"
    );
    Ok(())
}

fn source_path(project: &Path, digest: &str) -> Result<PathBuf> {
    ensure!(
        digest.len() == 64
            && digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "E_SOURCE_INTEGRITY: invalid source hash"
    );
    let project = destination(project, false)?;
    Ok(project
        .parent()
        .context("E_IO: missing project directory")?
        .join(".forge")
        .join("sources")
        .join(format!("{digest}.glb")))
}

pub fn store_source(project: &Path, digest: &str, bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() <= ronin_gltf::MAX_BYTES,
        "E_LIMIT: file exceeds 256 MiB"
    );
    ensure!(
        hash(bytes) == digest,
        "E_SOURCE_INTEGRITY: source hash mismatch"
    );
    let path = source_path(project, digest)?;
    if !install(&path, bytes, false)? {
        // Another project or writer won the race. Never repair a damaged
        // shared source by overwriting it silently.
        load_source(project, digest)?;
    }
    Ok(())
}

pub fn load_source(project: &Path, digest: &str) -> Result<Vec<u8>> {
    let path = destination(&source_path(project, digest)?, false)?;
    ensure!(
        metadata(&path)?.is_some(),
        "E_SOURCE_INTEGRITY: restore missing .forge/sources/{digest}.glb"
    );
    let bytes = read_limited(&path)?;
    ensure!(
        hash(&bytes) == digest,
        "E_SOURCE_INTEGRITY: restore damaged .forge/sources/{digest}.glb"
    );
    Ok(bytes)
}

/// A directory of related outputs becomes visible in one publication.
pub struct StageDir {
    temp: tempfile::TempDir,
    target: PathBuf,
}
impl StageDir {
    pub fn new(path: &Path) -> Result<Self> {
        ensure!(
            !path.try_exists()?,
            "E_DESTINATION_EXISTS: expected a new output directory"
        );
        let target = destination(path, true)?;
        let temp = tempfile::Builder::new()
            .prefix(".ronin-stage-")
            .tempdir_in(target.parent().context("E_IO: output parent")?)?;
        Ok(Self { temp, target })
    }
    pub fn path(&self) -> &Path {
        self.temp.path()
    }
    pub fn commit(self) -> Result<()> {
        crate::check_cancel()?;
        ensure!(
            !self.target.try_exists()?,
            "E_DESTINATION_EXISTS: output directory appeared"
        );
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            use rustix::fs::{CWD, RenameFlags, renameat_with};
            renameat_with(CWD, self.path(), CWD, &self.target, RenameFlags::NOREPLACE)
                .map_err(|e| io_error(e.into()))?;
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        fs::rename(self.path(), &self.target)?;
        let _ = self.temp.keep();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Barrier, thread};
    use tempfile::tempdir;

    #[test]
    fn concurrent_publish_has_one_winner_and_no_partial_file() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("baú e tampa/asset.glb");
        let barrier = Barrier::new(8);
        let results = thread::scope(|scope| {
            (0u8..8)
                .map(|id| {
                    let path = &path;
                    let barrier = &barrier;
                    scope.spawn(move || {
                        barrier.wait();
                        (id, publish(path, &vec![id; 65536], false))
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(results.iter().filter(|(_, r)| r.is_ok()).count(), 1);
        for (id, result) in results {
            match result {
                Ok(()) => assert_eq!(fs::read(&path)?, vec![id; 65536]),
                Err(e) => assert!(e.to_string().starts_with("E_DESTINATION_EXISTS"), "{e}"),
            }
        }
        publish(&path, b"revision", true)?;
        assert_eq!(fs::read(&path)?, b"revision");
        assert_eq!(fs::read_dir(path.parent().unwrap())?.count(), 1);
        Ok(())
    }

    #[test]
    fn sources_relocate_and_detect_corruption() -> Result<()> {
        let dir = tempdir()?;
        let project = dir.path().join("a/model.forge.json");
        let bytes = b"original";
        let digest = hash(bytes);
        assert!(store_source(&project, &digest, b"bad").is_err());
        assert!(load_source(&project, "../bad").is_err());
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| store_source(&project, &digest, bytes).unwrap());
            }
        });
        fs::rename(dir.path().join("a"), dir.path().join("moved"))?;
        let moved = dir.path().join("moved/model.forge.json");
        assert_eq!(load_source(&moved, &digest)?, bytes);
        let source = source_path(&moved, &digest)?;
        fs::write(&source, b"tampered")?;
        assert!(load_source(&moved, &digest).is_err());
        assert!(store_source(&moved, &digest, bytes).is_err());
        assert_eq!(fs::read(&source)?, b"tampered");
        fs::remove_file(&source)?;
        assert!(
            load_source(&moved, &digest)
                .unwrap_err()
                .to_string()
                .contains("E_SOURCE_INTEGRITY")
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_to_files_and_directories() -> Result<()> {
        use std::os::unix::fs::symlink;
        let dir = tempdir()?;
        let other = tempdir()?;
        let target = other.path().join("private");
        fs::write(&target, b"unchanged")?;
        let link = dir.path().join("output");
        symlink(&target, &link)?;
        for replace in [true, false] {
            assert!(
                publish(&link, b"bad", replace)
                    .unwrap_err()
                    .to_string()
                    .contains("E_PERMISSION")
            );
        }
        assert_eq!(fs::read(&target)?, b"unchanged");
        symlink(other.path(), dir.path().join(".forge"))?;
        let project = dir.path().join("a.forge.json");
        let digest = hash(b"asset");
        assert!(store_source(&project, &digest, b"asset").is_err());
        assert!(load_source(&project, &digest).is_err());
        assert!(!other.path().join("sources").exists());
        Ok(())
    }
}
