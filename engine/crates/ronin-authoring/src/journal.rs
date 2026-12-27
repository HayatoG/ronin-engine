//! A project writer stages complete private files, then atomically replaces
//! the journal head after installing all changed documents and the receipt.
//! Readers opening a Journal share this boundary. A raw filesystem observer
//! can see intermediate replacements until the next open repairs a torn write.
mod storage;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
use storage::{apply, archive, directory, metadata, read_record, snapshot, sync, write_record};
use tempfile::TempDir;

const RETAIN: usize = 64;
type Index = BTreeMap<String, String>;
type Delta = Vec<Change>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    path: String,
    before: Option<String>,
    after: Option<String>,
}

fn inverse(changes: &[Change]) -> Delta {
    changes
        .iter()
        .map(|c| Change {
            path: c.path.clone(),
            before: c.after.clone(),
            after: c.before.clone(),
        })
        .collect()
}

fn changes(old: &Index, new: &Index) -> Delta {
    old.keys()
        .chain(new.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|path| old.get(*path) != new.get(*path))
        .map(|path| Change {
            path: path.clone(),
            before: old.get(path).cloned(),
            after: new.get(path).cloned(),
        })
        .collect()
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    generation: u64,
    undo: Vec<Delta>,
    redo: Vec<Delta>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    generation: u64,
    id: String,
    changes: Delta,
    new_dirs: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    generation: u64,
    id: String,
    fingerprint: String,
    response: Value,
}

fn receipt(dir: &Path, id: &str) -> PathBuf {
    dir.join("receipts").join(hash(id.as_bytes()))
}

fn head(dir: &Path) -> Result<Head> {
    let head: Head = read_record(&dir.join("head.v1"))?.unwrap_or_default();
    ensure!(
        head.undo.len() + head.redo.len() <= RETAIN,
        "E_JOURNAL: history limit"
    );
    Ok(head)
}

/// Called under the writer lock, after recovery has consumed its own blobs.
fn prune(dir: &Path, head: &Head) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if entry.file_type()?.is_dir()
            && name
                .to_str()
                .and_then(|n| n.strip_prefix("stage-"))
                .is_some_and(|tail| {
                    tail.len() == 12 && tail.bytes().all(|b| b.is_ascii_alphanumeric())
                })
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    let live: BTreeSet<_> = head
        .undo
        .iter()
        .chain(&head.redo)
        .flatten()
        .flat_map(|c| [c.before.as_deref(), c.after.as_deref()])
        .flatten()
        .collect();
    for entry in fs::read_dir(dir.join("objects"))? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(key) = name.to_str()
            && key.len() == 64
            && key.bytes().all(|b| b.is_ascii_hexdigit())
            && !live.contains(key)
            && entry.file_type()?.is_file()
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn clear_pending(dir: &Path) -> Result<()> {
    fs::remove_file(dir.join("pending.v1"))?;
    sync(dir)
}

/// Generation is the commit marker. Recovery is idempotent, including
/// interruption while restoring old files or removing unfinished receipts.
fn recover(root: &Path, dir: &Path, current: u64) -> Result<()> {
    let Some(record) = read_record::<Pending>(&dir.join("pending.v1"))? else {
        return Ok(());
    };
    let request = receipt(dir, &record.id);
    let result = read_record::<Receipt>(&request)?;
    let objects = dir.join("objects");
    if current == record.generation {
        ensure!(
            result.is_some_and(|r| r.id == record.id && r.generation == current),
            "E_JOURNAL: missing committed receipt"
        );
        apply(root, &objects, &record.changes, true, |_| Ok(()))?;
    } else {
        ensure!(
            current.checked_add(1) == Some(record.generation),
            "E_JOURNAL: inconsistent generation"
        );
        apply(root, &objects, &inverse(&record.changes), true, |_| Ok(()))?;
        storage::remove_new_dirs(root, &record.new_dirs)?;
        if let Some(receipt) = result {
            ensure!(
                receipt.generation == record.generation && receipt.id == record.id,
                "E_JOURNAL: receipt generation mismatch"
            );
            fs::remove_file(request)?;
            sync(&dir.join("receipts"))?;
        }
    }
    clear_pending(dir)
}

fn revision(generation: u64, content: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"ronin.authoring.v1\0");
    hasher.update(&generation.to_le_bytes());
    hasher.update(content.as_bytes());
    hasher.finalize().to_hex().to_string()
}

pub struct Journal {
    root: PathBuf,
    metadata: PathBuf,
    stage: TempDir,
    original: Index,
    head: Head,
    history: Option<bool>,
    // Keep the lock until private work is discarded, including error returns.
    _writer: File,
}

impl Journal {
    pub fn open(root: &Path) -> Result<Self> {
        ensure!(
            metadata(root)?.is_some_and(|m| m.is_dir()),
            "E_PATH: project root"
        );
        let root = root.canonicalize()?;
        let private = root.join(".ronin");
        directory(&private)?;
        let dir = private.join("authoring");
        directory(&dir)?;
        let lock = dir.join("writer.lock");
        if let Some(meta) = metadata(&lock)? {
            ensure!(meta.is_file(), "E_PATH: lock");
        }
        let writer = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock)?;
        writer
            .try_lock()
            .context("E_CONFLICT: another project writer is active")?;
        directory(&dir.join("receipts"))?;
        directory(&dir.join("objects"))?;
        let head = head(&dir)?;
        recover(&root, &dir, head.generation)?;
        prune(&dir, &head)?;
        let stage = tempfile::Builder::new()
            .prefix("stage-")
            .rand_bytes(12)
            .tempdir_in(&dir)?;
        let original = snapshot(&root, Some(stage.path()))?;
        Ok(Self {
            root,
            metadata: dir,
            stage,
            original,
            head,
            history: None,
            _writer: writer,
        })
    }

    /// Only this copy may be edited or passed to authoring tools.
    pub fn dir(&self) -> &Path {
        self.stage.path()
    }

    pub fn revision(&self, content_hash: &str) -> String {
        revision(self.head.generation, content_hash)
    }

    pub fn next_revision(&self, content_hash: &str) -> String {
        revision(self.head.generation.saturating_add(1), content_hash)
    }

    fn check_private(&self) -> Result<()> {
        for dir in [
            self.root.join(".ronin"),
            self.metadata.clone(),
            self.metadata.join("objects"),
            self.metadata.join("receipts"),
            self.dir().to_owned(),
        ] {
            ensure!(
                metadata(&dir)?.is_some_and(|m| m.is_dir()),
                "E_PATH: missing private directory"
            );
        }
        Ok(())
    }

    pub fn diff(&self) -> Result<Value> {
        self.check_private()?;
        Ok(serde_json::to_value(changes(
            &self.original,
            &snapshot(self.dir(), None)?,
        ))?)
    }

    fn replay(&self, redo: bool) -> Result<Delta> {
        if redo {
            self.head
                .redo
                .last()
                .cloned()
                .context("E_REDO_EMPTY: no edit to redo")
        } else {
            Ok(inverse(
                self.head
                    .undo
                    .last()
                    .context("E_UNDO_EMPTY: no edit to undo")?,
            ))
        }
    }

    /// Preview one exact inverse or forward patch. The durable cursor is only
    /// moved by a later commit after the caller validates the staged result.
    pub fn history(&mut self, redo: bool) -> Result<()> {
        self.check_private()?;
        ensure!(
            self.history.is_none() && snapshot(self.dir(), None)? == self.original,
            "E_CONFLICT: expected an unmodified stage"
        );
        let delta = self.replay(redo)?;
        self.history = Some(redo);
        apply(
            self.dir(),
            &self.metadata.join("objects"),
            &delta,
            false,
            |_| Ok(()),
        )
    }

    /// Receipts are indexed by a hash, so request IDs never become filenames.
    pub fn previous(&self, id: &str, fingerprint: &str) -> Result<Option<Value>> {
        self.check_private()?;
        ensure!(
            !id.trim().is_empty()
                && !fingerprint.is_empty()
                && id.len() <= 1024
                && fingerprint.len() <= 4096,
            "E_IDEMPOTENCY: invalid request identifier or fingerprint"
        );
        let Some(r) = read_record::<Receipt>(&receipt(&self.metadata, id))? else {
            return Ok(None);
        };
        ensure!(
            r.id == id && r.generation <= self.head.generation,
            "E_JOURNAL: unexpected receipt"
        );
        ensure!(
            r.fingerprint == fingerprint,
            "E_IDEMPOTENCY: request body changed"
        );
        Ok(Some(r.response))
    }

    pub fn commit(&mut self, id: &str, fingerprint: &str, response: &Value) -> Result<()> {
        self.commit_with(id, fingerprint, response, |_| Ok(()))
    }

    fn advance(&self, delta: &Delta) -> Result<Head> {
        let mut next = self.head.clone();
        next.generation = next
            .generation
            .checked_add(1)
            .context("E_LIMIT: journal generation")?;
        if let Some(redo) = self.history {
            ensure!(
                delta == &self.replay(redo)?,
                "E_CONFLICT: staged history differs from original patch"
            );
            let (from, to) = if redo {
                (&mut next.redo, &mut next.undo)
            } else {
                (&mut next.undo, &mut next.redo)
            };
            to.push(from.pop().context("E_JOURNAL: missing history")?);
        } else if !delta.is_empty() {
            next.redo.clear();
            next.undo.push(delta.clone());
            if next.undo.len() > RETAIN {
                next.undo.remove(0);
            }
        }
        Ok(next)
    }

    fn commit_with(
        &mut self,
        id: &str,
        fingerprint: &str,
        response: &Value,
        after_write: impl Fn(usize) -> Result<()>,
    ) -> Result<()> {
        if let Some(prior) = self.previous(id, fingerprint)? {
            ensure!(prior == *response, "E_IDEMPOTENCY: prior response differs");
            return Ok(());
        }
        ensure!(
            metadata(&self.metadata.join("pending.v1"))?.is_none(),
            "E_JOURNAL: reopen for recovery"
        );
        ensure!(
            head(&self.metadata)?.generation == self.head.generation
                && snapshot(&self.root, None)? == self.original,
            "E_CONFLICT: project changed during validation"
        );
        let files = snapshot(self.dir(), None)?;
        let delta = changes(&self.original, &files);
        let next = self.advance(&delta)?;
        let objects = self.metadata.join("objects");
        let new_dirs = archive(&self.root, self.dir(), &objects, &delta)?;
        let generation = next.generation;
        let pending = Pending {
            generation,
            id: id.to_owned(),
            changes: delta,
            new_dirs,
        };
        write_record(&self.metadata.join("pending.v1"), &pending)?;
        let result = (|| -> Result<()> {
            apply(&self.root, &objects, &pending.changes, false, after_write)?;
            ensure!(
                snapshot(&self.root, None)? == files,
                "E_CONFLICT: concurrent project modification"
            );
            write_record(
                &receipt(&self.metadata, id),
                &Receipt {
                    generation,
                    id: id.to_owned(),
                    fingerprint: fingerprint.to_owned(),
                    response: response.clone(),
                },
            )?;
            write_record(&self.metadata.join("head.v1"), &next)
        })();
        if let Err(error) = result {
            // A directory sync may fail after a successful atomic rename.
            // Inspect the durable marker before deciding which side to keep.
            let actual = head(&self.metadata)?.generation;
            recover(&self.root, &self.metadata, actual)
                .with_context(|| format!("E_JOURNAL: recovery required after {error}"))?;
            if actual != generation {
                return Err(error);
            }
        } else {
            // The head has committed. A deferred cleanup is safe and is
            // completed before the next writer can observe the project.
            let _ = clear_pending(&self.metadata);
        }
        self.head = next;
        self.original = files;
        self.history = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
