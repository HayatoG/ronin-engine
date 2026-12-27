use anyhow::Result;
use ronin_forge::{Project, apply, edit::EditBatch, history, import};
use serde_json::json;
use std::fs;

#[test]
fn interrupted_checkpoint_is_reusable_and_branch_change_discards_redo() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let original = temp.path().join("source.glb");
    let path = temp.path().join("hero.forge.json");
    let fixture = ronin_fixtures::generate()?;
    fs::write(&original, &fixture["hero.glb"])?;
    import(&original, &path)?;
    let project = Project::open(&path)?;
    let initial = project.document.revision;
    let snapshots = temp.path().join(".forge/revisions");
    fs::create_dir_all(&snapshots)?;
    // A process stopped after writing the old generation but before renaming
    // the manifest. An incomplete unrelated temp file must never be selected.
    fs::copy(&path, snapshots.join(format!("{initial}.forge.json")))?;
    fs::write(temp.path().join(".unpublished"), "{")?;
    let batch = |revision: &str| -> Result<EditBatch> {
        Ok(serde_json::from_value(
            json!({"expected_revision":revision,"schema_version":1,"policy":"strict",
        "operations":[{"op":"node.scale_local","target":"Helmet","factor":[1.15,1.15,1.15],"pivot":"local_origin","scope":"instance"}]}),
        )?)
    };
    apply(&path, &batch(&initial)?)?;
    let edited = Project::open(&path)?;
    let last = history(&path, &edited.document.revision, false)?;
    assert_eq!(Project::open(&path)?.edited_bytes()?, fixture["hero.glb"]);
    let branch = apply(&path, &batch(last["revision"].as_str().unwrap())?)?;
    assert!(history(&path, branch["revision"].as_str().unwrap(), true).is_err());
    assert_eq!(Project::open(&path)?.document.generation, 3);
    assert_eq!(fs::read(original)?, fixture["hero.glb"]);
    Ok(())
}
