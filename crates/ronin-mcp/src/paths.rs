//! Reject links and non-regular files, including indirect accesses via the
//! Forge cache, revision store and generated preview filenames.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            ensure!(
                !m.is_symlink() && (m.is_file() || m.is_dir()),
                "E_PERMISSION: links and special files are forbidden"
            );
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    m.file_attributes() & 0x400 == 0,
                    "E_PERMISSION: reparse point"
                );
            }
            Ok(Some(m))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn root(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    for dir in absolute.ancestors() {
        #[cfg(target_os = "macos")]
        if dir == Path::new("/var") || dir == Path::new("/tmp") {
            continue;
        }
        ensure!(
            metadata(dir)?.is_some_and(|m| m.is_dir()),
            "E_PERMISSION: expected a local directory root"
        );
    }
    Ok(absolute.canonicalize()?)
}

fn private_store(dir: &Path, budget: &mut usize, depth: u32) -> Result<()> {
    ensure!(depth < 16, "E_LIMIT: storage directory nesting");
    let Some(meta) = metadata(dir)? else {
        return Ok(());
    };
    ensure!(meta.is_dir(), "E_PERMISSION: expected .forge directory");
    for entry in fs::read_dir(dir)? {
        *budget = budget.checked_sub(1).context("E_LIMIT: storage entries")?;
        let path = entry?.path();
        if metadata(&path)?.is_some_and(|m| m.is_dir()) {
            private_store(&path, budget, depth + 1)?;
        }
    }
    Ok(())
}

pub fn resolve(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        name.len() <= 4096 && !name.contains(['\\', ':', '\0']),
        "E_PERMISSION: relative paths only"
    );
    let mut path = root.to_owned();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(value) if !value.eq_ignore_ascii_case(".forge") => {
                path.push(value);
                metadata(&path)?;
            }
            Component::CurDir => (),
            _ => anyhow::bail!("E_PERMISSION: path outside the authorized root"),
        }
    }
    ensure!(path != root, "E_PERMISSION: expected path under root");
    private_store(
        &path
            .parent()
            .context("E_PERMISSION: parent")?
            .join(".forge"),
        &mut 8192,
        0,
    )?;
    Ok(path)
}

pub fn preview_files(out: &Path, views: &[String]) -> Result<()> {
    let check = |path: PathBuf| -> Result<()> {
        ensure!(
            metadata(&path)?.is_none(),
            "E_DESTINATION_EXISTS: preview output exists"
        );
        Ok(())
    };
    check(out.join("objects.json"))?;
    if views.len() == 4 {
        check(out.join("sheet.png"))?;
    }
    for view in views {
        ensure!(
            matches!(view.as_str(), "front" | "side" | "top" | "iso"),
            "E_CONTRACT: unknown view"
        );
        for suffix in ["", "-depth", "-normals", "-ids"] {
            check(out.join(format!("{view}{suffix}.png")))?;
        }
    }
    Ok(())
}
