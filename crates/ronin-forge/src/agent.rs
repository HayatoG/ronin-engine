//! Shared request and cancellation semantics for the CLI and MCP adapters.
use crate::{apply, plan, read_limited, recipe_edit};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    cell::RefCell,
    fs::{File, TryLockError},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type Budget = (Arc<AtomicBool>, Instant);
thread_local! {
    static ACTIVE:RefCell<Option<Budget>>=const{RefCell::new(None)};
}
struct Restore(Option<Budget>);
impl Drop for Restore {
    fn drop(&mut self) {
        ACTIVE.set(self.0.take());
    }
}

pub fn with_cancellation(
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
    f: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let _restore = Restore(ACTIVE.replace(Some((cancelled, deadline))));
    check_cancel()?;
    f()
}

pub fn check_cancel() -> Result<()> {
    ACTIVE.with_borrow(|active| {
        if let Some((flag, deadline)) = active {
            ensure!(
                !flag.load(Ordering::Acquire),
                "E_CANCELLED: request cancelled"
            );
            ensure!(Instant::now() < *deadline, "E_LIMIT: deadline elapsed");
        }
        Ok(())
    })
}

pub fn write_lock(file: &File) -> Result<()> {
    loop {
        check_cancel()?;
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
    }
}

pub fn error_code(e: &anyhow::Error) -> String {
    format!("{e:#}")
        .split([':', ' '])
        .find(|s| {
            s.starts_with("E_")
                && s.chars()
                    .all(|c| c == '_' || c.is_ascii_uppercase() || c.is_ascii_digit())
        })
        .unwrap_or(if e.is::<std::io::Error>() {
            "E_IO"
        } else {
            "E_INVALID_SOURCE"
        })
        .to_owned()
}

pub fn json_input(path: &Path) -> Result<Value> {
    ronin_gltf::parse_json(&read_limited(path)?).context("E_CONTRACT: invalid JSON")
}

pub fn is_recipe(path: &Path) -> Result<bool> {
    let doc = json_input(path)?;
    Ok(doc.get("source_hash").is_none() && doc.get("nodes").is_some())
}

pub fn agent_edit(project: &Path, batch: Value, publish: bool) -> Result<Value> {
    check_cancel()?;
    if is_recipe(project)? {
        return recipe_edit::edit_recipe(project, batch, publish);
    }
    let typed = serde_json::from_value(batch).context("E_CONTRACT: invalid batch")?;
    if publish {
        apply(project, &typed)
    } else {
        plan(project, &typed)
    }
}

#[test]
fn no_publication_when_cancelled_and_context_is_restored() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("blocked");
    let flag = Arc::new(AtomicBool::new(false));
    let result = with_cancellation(
        flag.clone(),
        Instant::now() + Duration::from_secs(1),
        || {
            flag.store(true, Ordering::Release);
            crate::storage::publish(&out, b"new", false)?;
            Ok(Value::Null)
        },
    );
    assert_eq!(error_code(&result.unwrap_err()), "E_CANCELLED");
    assert!(!out.exists());
    check_cancel().unwrap();
}
