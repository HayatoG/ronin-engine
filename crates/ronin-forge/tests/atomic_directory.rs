use anyhow::Result;
use ronin_forge::storage::{StageDir, publish};
use std::fs;

#[test]
fn competing_directories_never_mix_artifacts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dest = dir.path().join("output");
    let a = StageDir::new(&dest)?;
    let b = StageDir::new(&dest)?;
    publish(&a.path().join("one"), b"candidate 1", false)?;
    publish(&b.path().join("two"), b"candidate 2", false)?;
    assert!(!dest.exists());
    a.commit()?;
    assert!(b.commit().is_err());
    assert_eq!(fs::read(dest.join("one"))?, b"candidate 1");
    assert!(!dest.join("two").exists());
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}
