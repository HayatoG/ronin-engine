use super::*;

#[test]
fn contract_pins_action_outputs_and_resource_restrictions() {
    let schema = schema();
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["$defs"]["Action"]["enum"], json!(["scenario.run"]));
    assert_eq!(
        schema["$defs"]["Limits"]["properties"]["network"]["const"],
        false
    );
    assert_eq!(
        schema["$defs"]["Limits"]["properties"]["gpu"]["const"],
        false
    );
    assert_eq!(
        schema["properties"]["expected_artifacts"]["const"],
        json!(["job.json", "report.json", "receipt.json"])
    );
    assert_eq!(
        schema["properties"]["timeout_ms"]["maximum"].as_f64(),
        Some(120000.)
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unavailable_is_explicit() {
    assert!(
        create(Path::new("."), "complete_run", None, 100)
            .unwrap_err()
            .to_string()
            .starts_with("E_SANDBOX_UNAVAILABLE")
    );
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::{fs, path::PathBuf};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard")
    }

    #[test]
    fn exact_jobs_repeat_and_only_the_private_copy_takes_the_seed() -> Result<()> {
        let root = root();
        let job = create(&root, "complete_run", None, 15000)?;
        assert_eq!(job["seed"], 48291);
        assert_eq!(job, create(&root, "complete_run", Some(48291), 15000)?);
        let (seeded, stage) = worker::prepare(&root, "complete_run", Some(u64::MAX), 15000)?;
        assert_ne!(seeded.job_id.0, job["job_id"]);
        assert_eq!(serde_json::to_value(seeded.hashes)?, job["hashes"]);
        assert_eq!(
            ronin_testkit::load(&stage.root, "complete_run")?.seed,
            u64::MAX
        );
        assert_eq!(ronin_testkit::load(&root, "complete_run")?.seed, 48291);
        assert!(create(&root, "complete_run", None, 0).is_err());
        assert!(create(&root, "complete_run", None, 120001).is_err());
        assert!(create(&root, "../outside", None, 100).is_err());
        Ok(())
    }

    #[test]
    fn tampering_never_starts_a_child_or_claims_an_output_directory() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let out = temp.path().join("never");
        let stage = crate::isolation::Snapshot::new(&root(), "locked_gate")?;
        let job = create(&stage.root, "locked_gate", None, 1000)?;
        let check = |job: &Value, code: &str| {
            let failed = worker::execute(&stage.root, job, &out, &AtomicBool::new(false), |_| {
                panic!("unexpected process")
            })
            .unwrap_err();
            assert!(failed.to_string().starts_with(code), "{failed}");
            assert!(!out.exists());
        };
        for (pointer, bad, code) in [
            ("/action", json!("command.run"), "E_CONTRACT"),
            ("/schema_version", json!(2), "E_VERSION"),
            ("/expected_artifacts/0", json!("../escape"), "E_INTEGRITY"),
            (
                "/hashes/executable",
                json!("f".repeat(64)),
                "E_INCOMPATIBLE",
            ),
            ("/hashes/script", json!("f".repeat(64)), "E_INTEGRITY"),
            ("/platform/arch", json!("other"), "E_INCOMPATIBLE"),
            ("/resources/network", json!(true), "E_INTEGRITY"),
            ("/resources/workers", json!(2), "E_INTEGRITY"),
            ("/seed", json!(12), "E_INTEGRITY"),
            ("/timeout_ms", json!(999), "E_INTEGRITY"),
        ] {
            let mut changed = job.clone();
            *changed.pointer_mut(pointer).unwrap() = bad;
            check(&changed, code);
        }
        let mut unknown = job.clone();
        unknown["argv"] = json!(["other"]);
        check(&unknown, "E_CONTRACT");
        fs::write(stage.root.join("input/actions.json"), "{}")?;
        check(&job, "E_INTEGRITY");
        Ok(())
    }

    #[test]
    fn pre_cancel_retains_receipt_and_never_overwrites_evidence() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let out = temp.path().join("evidence");
        let job = create(&root(), "locked_gate", Some(78), 5000)?;
        let stopped = AtomicBool::new(true);
        let err = worker::execute(&root(), &job, &out, &stopped, |_| {
            panic!("unexpected process")
        })
        .unwrap_err();
        assert!(err.to_string().starts_with("E_CANCELLED:"));
        let bytes = fs::read(out.join("receipt.json"))?;
        let receipt: Value = serde_json::from_slice(&bytes)?;
        assert!(receipt["worker_pid"].is_null());
        assert_eq!(receipt["seed"], 78);
        assert_eq!(receipt["code"], "E_CANCELLED");
        assert!(
            run(&root(), &job, &out, &stopped)
                .unwrap_err()
                .to_string()
                .starts_with("E_CONFLICT")
        );
        assert_eq!(bytes, fs::read(out.join("receipt.json"))?);
        Ok(())
    }
}
