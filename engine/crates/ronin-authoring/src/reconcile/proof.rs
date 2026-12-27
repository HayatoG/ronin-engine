use super::*;

fn batch(root: &Path, id: &str, op: Value) -> Result<Batch> {
    let project = ronin_project::load(root)?;
    Ok(serde_json::from_value(
        json!({"schema_version":1,"project_id":project.id,
        "request_id":id,"expected_revision":crate::revision(root)?,"operations":[op]}),
    )?)
}

/// Rehearse the three proposals on a clean courtyard fixture. Even the final
/// publication targets a disposable copy, never the supplied checkout.
pub fn verify(root: &Path) -> Result<Value> {
    let sandbox = Journal::open(root)?;
    let dir = sandbox.dir();
    let color = json!([0.32, 0.18, 0.07, 1.0]);
    let material = batch(
        dir,
        "art",
        json!({"op":"forge.apply","asset_id":"chest_oak",
        "expected_asset_revision":crate::inspect(dir,"chest_oak")?["asset_revision"],
        "operations":[{"op":"recipe.set_material","material":"oak","color":color}]}),
    )?;
    let gameplay = batch(
        dir,
        "gameplay",
        json!({"op":"component.set","scene":"courtyard",
        "entity_id":"gate_frame","component":"Interaction","value":{"range_m":1.75}}),
    )?;
    let rival = batch(
        dir,
        "gate",
        json!({"op":"forge.set_parameter","asset_id":"gate_frame",
        "expected_asset_revision":crate::inspect(dir,"gate_frame")?["asset_revision"],
        "parameter":"clear_width_m","value":0.82}),
    )?;
    let conflict = reconcile(dir, &gameplay, &rival, "contested")?;
    let row = &conflict["conflicts"][0];
    ensure!(
        conflict["code"] == "E_RECONCILE_CONFLICT"
            && conflict["batch"].is_null()
            && row["id"] == "gate_frame"
            && row["left"] == 1.75
            && row["right"]
                .as_f64()
                .is_some_and(|n| (n - 0.82).abs() < 1e-6),
        "E_RECONCILE: missing instance/recipe conflict {conflict}"
    );
    let merged = reconcile(dir, &material, &gameplay, "verified")?;
    ensure!(
        merged["ok"] == true && crate::revision(dir)? == material.expected_revision,
        "E_RECONCILE: unexpected result {merged}"
    );
    let combined: Batch = serde_json::from_value(merged["batch"].clone())?;
    let plan = execute(dir, Mode::Plan, &combined, None)?;
    let applied = execute(dir, Mode::Apply, &combined, None)?;
    ensure!(
        plan["changed"] == merged["changed"]
            && applied["changed"] == plan["changed"]
            && applied["revision"] == merged["proposed_revision"],
        "E_RECONCILE: proposal drift"
    );
    let checks = retest(dir)?;
    ensure!(
        !checks.is_empty()
            && merged["tests"] == json!(checks)
            && checks.iter().all(|check| check["ok"] == true),
        "E_RECONCILE: combined acceptance"
    );
    let gate = ronin_scene::load(dir, "courtyard")?;
    let observed = gate.world.component(&"gate_frame".into(), "Interaction")?;
    let oak = crate::inspect(dir, "chest_oak")?;
    let actual: [f32; 4] = serde_json::from_value(oak["recipe"]["materials"]["oak"].clone())?;
    ensure!(
        actual == serde_json::from_value::<[f32; 4]>(color)? && observed["range_m"] == 1.75,
        "E_RECONCILE: one branch lost"
    );
    Ok(
        json!({"ok":true,"revision_before":material.expected_revision,"revision":applied["revision"],
        "material":merged["candidate_revisions"]["left"],"gameplay":merged["candidate_revisions"]["right"],
        "concurrent":conflict["candidate_revisions"]["right"],"conflicts":conflict["conflicts"],
        "tests":checks,"oak":actual,"interaction_range_m":observed["range_m"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    // Keep compiled-script deadlines intact when the test harness runs many
    // independent proof copies on a saturated build host.
    static PROOF: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn fixture() -> Result<TempDir> {
        fn copy(source: &Path, target: &Path) -> Result<()> {
            for e in fs::read_dir(source)? {
                let e = e?;
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let dest = target.join(e.file_name());
                if e.file_type()?.is_dir() {
                    fs::create_dir(&dest)?;
                    copy(&e.path(), &dest)?;
                } else if e.file_type()?.is_file() {
                    fs::copy(e.path(), dest)?;
                }
            }
            Ok(())
        }
        let tmp = tempfile::tempdir()?;
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard"),
            tmp.path(),
        )?;
        Ok(tmp)
    }

    fn component(
        root: &Path,
        name: &str,
        id: &str,
        component: &str,
        value: Value,
    ) -> Result<Batch> {
        batch(
            root,
            name,
            json!({"op":"component.set","scene":"courtyard",
            "entity_id":id,"component":component,"value":value}),
        )
    }

    #[test]
    fn three_revisions_combine_or_conflict_without_publishing() -> Result<()> {
        let _guard = PROOF.lock().unwrap();
        let tmp = fixture()?;
        let base = crate::revision(tmp.path())?;
        let result = verify(tmp.path())?;
        assert_eq!(result["tests"].as_array().unwrap().len(), 3);
        assert_eq!(crate::revision(tmp.path())?, base);
        Ok(())
    }

    #[test]
    fn overlapping_fields_and_inherited_instances_are_reserved() -> Result<()> {
        let _guard = PROOF.lock().unwrap();
        let tmp = fixture()?;
        let root = tmp.path();
        let a = component(root, "left", "sun", "Light", json!({"intensity":1.1}))?;
        let b = component(root, "right", "sun", "Light", json!({"intensity":2.0}))?;
        let collision = reconcile(root, &a, &b, "merged")?;
        let row = &collision["conflicts"][0];
        assert_eq!(row["field"], "Light.intensity");
        assert_eq!(row["left"], 1.1);
        assert_eq!(row["right"], 2.0);
        let p = batch(
            root,
            "prefab",
            json!({"op":"prefab.set","prefab_id":"chest",
            "component":"Tag","value":{"value":"bronze"}}),
        )?;
        let instance = component(
            root,
            "local",
            "reward_chest",
            "Tag",
            json!({"value":"stone"}),
        )?;
        let collision = reconcile(root, &p, &instance, "merged")?;
        assert_eq!(collision["code"], "E_RECONCILE_CONFLICT");
        assert!(
            collision["conflicts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["id"] == "reward_chest")
        );
        let color = component(root, "color", "sun", "Light", json!({"color":[1,0.6,0.4]}))?;
        let merged = reconcile(root, &a, &color, "combined")?;
        assert_eq!(merged["ok"], true);
        Ok(())
    }

    #[test]
    fn nested_native_width_and_fork_both_depend_on_the_same_asset() -> Result<()> {
        let _guard = PROOF.lock().unwrap();
        let tmp = fixture()?;
        let root = tmp.path();
        let revision = crate::inspect(root, "gate_frame")?["asset_revision"].clone();
        let a = batch(
            root,
            "left",
            json!({"op":"forge.set_parameter","asset_id":"gate_frame",
            "expected_asset_revision":revision,"parameter":"clear_width_m","value":1.0}),
        )?;
        let nested = |name: &str| {
            batch(
                root,
                "right",
                json!({"op":"forge.apply","asset_id":"gate_frame",
            "expected_asset_revision":revision,"operations":[{"op":name,"parameter":"clear_width_m","value":1.25}]}),
            )
        };
        let overlap = reconcile(root, &a, &nested("recipe.set_parameter")?, "overlap")?;
        let row = &overlap["conflicts"][0];
        assert_eq!(row["id"], "gate_frame");
        assert_eq!(row["left"], 1.0);
        assert_eq!(row["right"], 1.25);
        let fork = batch(
            root,
            "fork",
            json!({"op":"asset.fork","asset_id":"gate_frame",
            "expected_asset_revision":revision,"new_id":"second_gate"}),
        )?;
        let conflict = reconcile(root, &a, &fork, "contested")?;
        assert_eq!(conflict["conflicts"][0]["via"]["id"], "second_gate");
        assert!(reconcile(root, &a, &nested("recipe.missing")?, "unknown").is_err());
        Ok(())
    }

    #[test]
    fn stale_bases_and_failed_acceptance_never_issue_a_batch() -> Result<()> {
        let _guard = PROOF.lock().unwrap();
        let tmp = fixture()?;
        let root = tmp.path();
        let visual = component(root, "visual", "sun", "Light", json!({"intensity":0.8}))?;
        let mut gameplay = component(
            root,
            "gameplay",
            "key",
            "Interaction",
            json!({"range_m":0.01}),
        )?;
        let failed = reconcile(root, &visual, &gameplay, "reject")?;
        assert_eq!(failed["code"], "E_RECONCILE_TEST");
        assert!(failed["batch"].is_null());
        assert_eq!(crate::revision(root)?, visual.expected_revision);
        execute(root, Mode::Apply, &visual, None)?;
        let stale = reconcile(root, &visual, &gameplay, "stale")?;
        assert_eq!(stale["code"], "E_REVISION_CONFLICT");
        assert!(stale["batch"].is_null());
        gameplay.expected_revision = crate::revision(root)?;
        let changed = component(root, "color", "sun", "Light", json!({"color":[1,0.2,0.1]}))?;
        fs::rename(root.join("tests"), root.join("archive"))?;
        let absent = reconcile(root, &changed, &gameplay, "absent")?;
        assert_eq!(absent["code"], "E_RECONCILE_UNVERIFIED");
        assert!(absent["batch"].is_null());
        Ok(())
    }
}
