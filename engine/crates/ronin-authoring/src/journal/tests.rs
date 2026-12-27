use super::*;
use anyhow::bail;
use serde_json::json;
use std::{env, process::Command};
use tempfile::tempdir;

fn fixture() -> Result<TempDir> {
    let root = tempdir()?;
    let p = root.path();
    fs::write(p.join("ronin.toml"), b"config")?;
    for dir in ROOTS_FOR_TEST {
        fs::create_dir_all(p.join(dir))?;
    }
    fs::write(p.join("scenes/main.scene.json"), b"before")?;
    fs::write(p.join("assets/source/gate.forge.json"), b"narrow")?;
    fs::write(p.join("scripts/game.json"), b"old script")?;
    fs::write(p.join("dist/untouched"), b"distribution")?;
    fs::write(p.join(".ronin/private"), b"cache")?;
    fs::write(p.join("README.md"), b"unrelated")?;
    Ok(root)
}

const ROOTS_FOR_TEST: [&str; 9] = [
    "assets/source",
    "scenes",
    "prefabs",
    "scripts",
    "src",
    "input",
    "tests",
    ".ronin",
    "dist",
];

fn edit(j: &Journal) -> Result<()> {
    fs::create_dir_all(j.dir().join("assets/model/new"))?;
    fs::write(j.dir().join("assets/model/new/model.glb"), [0, 1, 2, 3])?;
    fs::write(j.dir().join("assets/source/gate.forge.json"), b"wide")?;
    fs::write(j.dir().join("scenes/main.scene.json"), b"after")?;
    fs::remove_file(j.dir().join("scripts/game.json"))?;
    Ok(())
}

#[test]
fn private_preview_persistent_receipt_and_history_branches() -> Result<()> {
    let root = fixture()?;
    let p = root.path();
    let before = snapshot(p, None)?;
    let mut j = Journal::open(p)?;
    for skipped in [".ronin", "README.md", "dist"] {
        assert!(!j.dir().join(skipped).exists());
    }
    assert_eq!(j.diff()?, json!([]));
    let initial = j.revision("A");
    let planned = j.next_revision("B");
    edit(&j)?;
    let diff = j.diff()?;
    assert_eq!(
        diff[0],
        json!({"path":"assets/model/new/model.glb","before":null,"after":hash(&[0,1,2,3])})
    );
    assert_eq!(diff[1]["before"], hash(b"narrow"));
    assert_eq!(diff[1]["after"], hash(b"wide"));
    assert_eq!(diff[3]["after"], Value::Null);
    assert_eq!(snapshot(p, None)?, before);
    let reply = json!({"ok":true,"revision":planned,"diff":diff});
    j.commit("request/1", "body", &reply)?;
    assert_eq!(j.revision("B"), planned);
    let after = snapshot(p, None)?;
    assert_ne!(before, after);
    drop(j);

    let mut j = Journal::open(p)?;
    assert_eq!(j.previous("request/1", "body")?, Some(reply.clone()));
    assert!(
        j.previous("request/1", "other")
            .unwrap_err()
            .to_string()
            .contains("E_IDEMPOTENCY")
    );
    j.commit("request/1", "body", &reply)?;
    assert_eq!(j.revision("B"), planned);
    j.history(false)?;
    assert_eq!(snapshot(j.dir(), None)?, before);
    assert_eq!(snapshot(p, None)?, after);
    drop(j); // Validation rejected the inverse. History must remain intact.
    let mut j = Journal::open(p)?;
    j.history(false)?;
    j.commit("undo1", "body", &json!({}))?;
    assert_eq!(snapshot(p, None)?, before);
    assert_ne!(j.revision("A"), initial);
    drop(j);
    let mut j = Journal::open(p)?;
    j.history(true)?;
    assert_eq!(snapshot(j.dir(), None)?, after);
    j.commit("redo", "body", &json!({}))?;
    assert_eq!(snapshot(p, None)?, after);
    assert_ne!(j.revision("B"), planned);
    j.history(false)?;
    j.commit("undo2", "body", &json!({}))?;
    fs::write(j.dir().join("src/logic.ts"), b"another edit")?;
    j.commit("branch", "body", &json!({}))?;
    assert!(
        j.history(true)
            .unwrap_err()
            .to_string()
            .contains("E_REDO_EMPTY")
    );
    assert_eq!(fs::read(p.join("dist/untouched"))?, b"distribution");
    assert_eq!(fs::read(p.join(".ronin/private"))?, b"cache");
    Ok(())
}

#[test]
fn failure_mid_publish_reverts_created_replaced_and_deleted_documents() -> Result<()> {
    let root = fixture()?;
    let p = root.path();
    let mut j = Journal::open(p)?;
    let old = j.revision("A");
    let before = snapshot(p, None)?;
    edit(&j)?;
    let err = j
        .commit_with("id", "fp", &json!({}), |i| {
            if i == 3 {
                bail!("simulated IO error");
            }
            Ok(())
        })
        .unwrap_err();
    assert!(err.to_string().contains("simulated IO error"), "{err:?}");
    assert_eq!(snapshot(p, None)?, before);
    assert!(!p.join("assets/model").exists());
    assert_eq!(j.revision("A"), old);
    assert_eq!(j.previous("id", "fp")?, None);
    assert!(!j.metadata.join("pending.v1").exists());
    j.commit("id", "fp", &json!({}))?;
    assert_eq!(j.previous("id", "fp")?, Some(json!({})));
    Ok(())
}

// This helper exits without unwinding to exercise loss of a writer process,
// including an abandoned stage directory and an OS-released lock.
#[test]
fn writer_process() -> Result<()> {
    let Some(root) = env::var_os("RONIN_TEST_JOURNAL_ROOT") else {
        return Ok(());
    };
    let path = PathBuf::from(root);
    if env::var_os("RONIN_TEST_LOCKED").is_some() {
        let error = Journal::open(&path)
            .err()
            .context("second writer accepted")?;
        ensure!(error.to_string().contains("E_CONFLICT"), "{error:?}");
        return Ok(());
    }
    let mut j = Journal::open(&path)?;
    edit(&j)?;
    j.commit_with("interrupted", "fp", &json!({}), |i| {
        if i == 1 {
            std::process::exit(47);
        }
        Ok(())
    })?;
    bail!("writer unexpectedly survived")
}

fn child(path: &Path) -> Result<Command> {
    let mut child = Command::new(env::current_exe()?);
    child
        .args(["--exact", "journal::tests::writer_process"])
        .env("RONIN_TEST_JOURNAL_ROOT", path);
    Ok(child)
}

#[test]
fn process_lock_and_abrupt_exit_recover_on_next_open() -> Result<()> {
    let root = fixture()?;
    let p = root.path();
    let mut j = Journal::open(p)?;
    fs::write(j.dir().join("src/existing.ts"), b"x")?;
    j.commit("first", "fp", &json!(1))?;
    let before = snapshot(p, None)?;
    let revision = j.revision("original");
    let denied = child(p)?.env("RONIN_TEST_LOCKED", "yes").output()?;
    assert!(denied.status.success(), "{denied:?}");
    drop(j);
    let interrupted = child(p)?.output()?;
    assert_eq!(interrupted.status.code(), Some(47), "{interrupted:?}");
    assert_ne!(snapshot(p, None)?, before);
    let mut j = Journal::open(p)?;
    assert_eq!(snapshot(p, None)?, before);
    assert_eq!(
        fs::read_dir(&j.metadata)?
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("stage-"))
            .count(),
        1
    );
    assert_eq!(j.revision("original"), revision);
    assert_eq!(j.previous("interrupted", "fp")?, None);
    assert_eq!(j.previous("first", "fp")?, Some(json!(1)));
    j.history(false)?;
    assert!(!j.dir().join("src/existing.ts").exists());
    Ok(())
}

#[test]
fn changed_source_or_edited_inverse_is_never_overwritten() -> Result<()> {
    let root = fixture()?;
    let p = root.path();
    let mut j = Journal::open(p)?;
    edit(&j)?;
    fs::write(p.join("src/concurrent.ts"), b"external")?;
    let error = j.commit("id", "fp", &json!({})).unwrap_err();
    assert!(error.to_string().contains("E_CONFLICT"));
    assert_eq!(fs::read(p.join("src/concurrent.ts"))?, b"external");
    drop(j);
    let mut j = Journal::open(p)?;
    edit(&j)?;
    j.commit("id", "fp", &json!({}))?;
    j.history(false)?;
    fs::write(j.dir().join("src/concurrent.ts"), b"extra mutation")?;
    assert!(j.commit("undo", "fp", &json!({})).is_err());
    assert_eq!(fs::read(p.join("src/concurrent.ts"))?, b"external");
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_and_malformed_history_paths_are_refused() -> Result<()> {
    use std::os::unix::fs::symlink;
    let root = fixture()?;
    let p = root.path();
    let outside = tempdir()?;
    let file = outside.path().join("important");
    fs::write(&file, b"safe")?;
    symlink(&file, p.join("src/escape"))?;
    assert!(Journal::open(p).is_err());
    fs::remove_file(p.join("src/escape"))?;
    let mut j = Journal::open(p)?;
    symlink(outside.path(), j.dir().join("assets/alias"))?;
    assert!(j.diff().is_err());
    assert!(j.commit("id", "fp", &json!({})).is_err());
    for path in [
        "src/../outside",
        "../escape",
        "/outside",
        "assets/../../a",
        r"src\..\outside",
        ".ronin/lock",
        "src/.ronin/lock",
        "dist/foo",
    ] {
        let bad = Change {
            path: path.into(),
            before: None,
            after: Some(hash(b"unsafe")),
        };
        assert!(apply(p, &j.metadata.join("objects"), &[bad], false, |_| Ok(())).is_err());
    }
    drop(j);
    fs::rename(p.join(".ronin"), p.join("previous"))?;
    symlink(outside.path(), p.join(".ronin"))?;
    assert!(Journal::open(p).is_err());
    assert_eq!(fs::read(file)?, b"safe");
    assert!(!outside.path().join("authoring").exists());
    Ok(())
}

#[test]
fn recovery_after_head_publish_keeps_commit_and_receipt() -> Result<()> {
    let root = fixture()?;
    let p = root.path();
    let mut j = Journal::open(p)?;
    edit(&j)?;
    let delta: Delta = serde_json::from_value(j.diff()?)?;
    j.commit("confirmed", "fp", &json!({"ok":true}))?;
    let confirmed = snapshot(p, None)?;
    let key = hash(b"unreferenced");
    let garbage = j.metadata.join("objects").join(key);
    fs::write(&garbage, b"unreferenced")?;
    // Crash between the atomic head rename and removal of the intent log.
    write_record(
        &j.metadata.join("pending.v1"),
        &Pending {
            generation: j.head.generation,
            id: "confirmed".into(),
            changes: delta,
            new_dirs: vec![],
        },
    )?;
    drop(j);
    let mut j = Journal::open(p)?;
    assert_eq!(j.previous("confirmed", "fp")?, Some(json!({"ok":true})));
    assert_eq!(snapshot(p, None)?, confirmed);
    assert!(!garbage.exists());
    assert!(!j.metadata.join("pending.v1").exists());
    j.history(false)?;
    Ok(())
}
