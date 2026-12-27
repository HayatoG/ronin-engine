use super::*;

// These synthetic reports exercise the state machine only. The production path
// runs Cargo unconditionally and never consumes a caller-provided command list.
fn sample(root: &Path, id: &str) -> Result<Proof> {
    let hash = checks::inputs(root, false)?;
    let log = format!(".ronin/evidence/{id}/commands.log");
    atomic(&root.join(&log), b"synthetic log", false)?;
    let mut doc = json!({"milestone": id,"input_hash":hash,"ok":true,"log":log,
        "command":"synthetic", "commands":checks::base(),"log_hash":digest(b"synthetic log")});
    let path = if id == "F1-F6" {
        doc["commands"] = json!(checks::transfer());
        doc["checkpoints"] = json!(checkpoints(root)?);
        REPORT.into()
    } else {
        format!(".ronin/evidence/{id}/summary.json")
    };
    let bytes = serde_json::to_vec(&doc)?;
    atomic(&root.join(&path), &bytes, false)?;
    Ok(Proof {
        milestone: id.into(),
        command: "synthetic".into(),
        input_hash: hash,
        digest: digest(&bytes),
        evidence: path,
    })
}

#[test]
fn transfer_rejects_incomplete_stale_and_tampered_proof() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut state = recover(root)?;
    assert!(state.advance(root).is_err());
    assert!(!root.join(".ronin").exists());
    let lockfile = root.join("Cargo.lock");
    fs::write(&lockfile, "one")?;
    for id in &ORDER[..14] {
        assert!(checkpoints(root).is_err());
        let proof = sample(root, id)?;
        state.checkpoint(proof, "continue".into(), vec![])?;
        save(root, &mut state)?;
    }
    let handoff = sample(root, "F1-F6")?;
    assert!(state.advance(root).is_err());
    state.handoff = Some(handoff);
    save(root, &mut state)?;
    fs::write(&lockfile, "two")?;
    assert!(state.advance(root).is_err());
    fs::write(&lockfile, "one")?;
    let saved = fs::read(root.join(REPORT))?;
    fs::write(root.join(REPORT), r#"{"ok":true}"#)?;
    assert!(state.advance(root).is_err());
    fs::write(root.join(REPORT), saved)?;
    let cursor = fs::read(root.join(CURSOR))?;
    assert!(state.advance(root)?);
    save(root, &mut state)?;
    assert!(!root.join("engine").exists());
    fs::write(root.join(CURSOR), cursor)?;
    assert_eq!(recover(root)?, state);
    fs::write(root.join(CURSOR), "{")?;
    assert_eq!(recover(root)?, state);
    fs::remove_file(root.join(CURSOR))?;
    let mut resumed = recover(root)?;
    assert!(!resumed.advance(root)?);
    assert_eq!(resumed, state);
    assert_eq!(resumed.milestone, "E00");
    resumed.checkpoint(sample(root, "E00")?, "next".into(), vec![])?;
    save(root, &mut resumed)?;
    assert!(!resumed.advance(root)?);
    assert_eq!(resumed.milestone, "E01");
    Ok(())
}

#[test]
fn input_hash_includes_recipes_but_skips_runtime_and_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let h = checks::inputs(root, false)?;
    fs::create_dir(root.join("engine"))?;
    fs::write(root.join("engine/Cargo.toml"), "one")?;
    atomic(&root.join(CURSOR), b"{}", false)?;
    assert_eq!(checks::inputs(root, false)?, h);
    assert_ne!(checks::inputs(root, true)?, h);
    fs::write(root.join("chest.forge.json"), "{}")?;
    assert_ne!(checks::inputs(root, false)?, h);
    Ok(())
}

#[test]
fn concurrent_writers_recheck_milestone_under_lock() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let writers = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| -> Result<bool> {
                    let _guard = lock(root)?;
                    let mut state = recover(root)?;
                    if state.milestone != "M00" {
                        return Ok(false);
                    }
                    state.checkpoint(sample(root, "M00")?, "continue".into(), vec![])?;
                    save(root, &mut state)?;
                    Ok(true)
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().unwrap())
            .collect::<Result<Vec<_>>>()
    })?;
    assert_eq!(writers.iter().filter(|&&v| v).count(), 1);
    assert_eq!(recover(root)?.revision, 2);
    Ok(())
}
