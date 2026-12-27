//! The private directory is the access boundary, even on systems where
//! socket permissions alone are insufficient. No UID or path from the
//! environment, request or project is used as an authority.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::ErrorKind,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

pub(super) const BOOT: Duration = Duration::from_secs(15);
pub(super) const POLL: Duration = Duration::from_millis(10);

pub(super) struct Endpoint {
    pub root: PathBuf,
    pub path: PathBuf,
    uid: u32,
}

fn file_is_owned(meta: &fs::Metadata, uid: u32) -> bool {
    meta.uid() == uid && meta.nlink() == 1 && meta.permissions().mode() & 0o077 == 0
}

impl Endpoint {
    pub(super) fn new(root: &Path, read_only: bool) -> Result<Self> {
        let root = root
            .canonicalize()
            .context("E_PATH: resolving IPC project")?;
        ensure!(root.is_dir(), "E_PATH: expected project directory");
        let base = Path::new("/tmp").canonicalize()?;
        let parent = fs::metadata(&base)?;
        ensure!(
            parent.uid() == 0 && parent.mode() & 0o1000 != 0,
            "E_PATH: expected system sticky temporary directory"
        );
        // A private file created by this process supplies its effective UID
        // without invoking a shell, trusting $UID, or using unsafe calls.
        let uid = tempfile::tempfile_in(&base)?.metadata()?.uid();
        let dir = base.join(format!("ronin-ipc-{uid}"));
        if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir)
            && e.kind() != ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        let meta = fs::symlink_metadata(&dir)?;
        ensure!(
            meta.is_dir() && meta.uid() == uid && meta.mode() & 0o777 == 0o700,
            "E_PATH: IPC directory must be private and owned by this user"
        );
        let mut hash = blake3::Hasher::new();
        hash.update(b"ronin-ipc-v1\0");
        hash.update(&[read_only as u8]);
        hash.update(root.as_os_str().as_bytes());
        let path = dir.join(format!("{}.sock", &hash.finalize().to_hex()[..32]));
        Ok(Self { root, path, uid })
    }

    fn lock_file(&self, suffix: &str) -> Result<File> {
        // Lock files remain in place. Removing one while a waiting process
        // still has its descriptor would create two independent owners.
        let path = self.path.with_extension(suffix);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            meta => {
                let meta = meta?;
                ensure!(
                    meta.is_file() && file_is_owned(&meta, self.uid),
                    "E_PATH: unsafe IPC lock"
                );
            }
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)?;
        ensure!(
            file_is_owned(&file.metadata()?, self.uid),
            "E_PATH: unsafe IPC lock owner"
        );
        Ok(file)
    }

    /// Serialize autostarts, without holding a client lock while the command runs.
    pub(super) fn launching(&self) -> Result<File> {
        let lock = self.lock_file("launch")?;
        let deadline = Instant::now() + BOOT;
        while !try_acquire(&lock)? {
            ensure!(Instant::now() < deadline, "E_IO: IPC startup timed out");
            thread::sleep(POLL);
        }
        Ok(lock)
    }

    pub(super) fn occupied(&self) -> Result<bool> {
        Ok(!try_acquire(&self.lock_file("owner")?)?)
    }

    fn socket_metadata(&self) -> Result<Option<fs::Metadata>> {
        match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            meta => {
                let meta = meta?;
                ensure!(
                    meta.file_type().is_socket() && meta.uid() == self.uid && meta.nlink() == 1,
                    "E_PATH: unsafe IPC socket"
                );
                Ok(Some(meta))
            }
        }
    }

    pub(super) fn connect(&self) -> Result<Option<UnixStream>> {
        let Some(meta) = self.socket_metadata()? else {
            return Ok(None);
        };
        match UnixStream::connect(&self.path) {
            Ok(stream) => {
                ensure!(
                    file_is_owned(&meta, self.uid),
                    "E_PATH: unsafe socket permissions"
                );
                Ok(Some(stream))
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn bind(&self) -> Result<Server<'_>> {
        let owner = self.lock_file("owner")?;
        ensure!(
            try_acquire(&owner)?,
            "E_CONFLICT: IPC daemon already active"
        );
        if self.socket_metadata()?.is_some() {
            // An owner killed by the OS may have left just the socket node.
            // Never unlink a live foreign endpoint or a non-socket entry.
            match UnixStream::connect(&self.path) {
                Ok(_) => bail!("E_CONFLICT: IPC socket already active"),
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => fs::remove_file(&self.path)?,
                Err(e) => return Err(e.into()),
            }
        }
        let listener = UnixListener::bind(&self.path)?;
        fs::set_permissions(&self.path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Server {
            listener,
            endpoint: self,
            _owner: owner,
        })
    }
}

fn try_acquire(file: &File) -> Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Keep ownership through the last in-flight request, even after unlinking.
pub(super) struct Server<'a> {
    pub listener: UnixListener,
    endpoint: &'a Endpoint,
    _owner: File,
}

impl Server<'_> {
    pub(super) fn unlink(&self) {
        if let Ok(Some(_)) = self.endpoint.socket_metadata() {
            let _ = fs::remove_file(&self.endpoint.path);
        }
    }
}

impl Drop for Server<'_> {
    fn drop(&mut self) {
        self.unlink();
    }
}
