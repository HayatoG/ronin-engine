use anyhow::{Context, Result, ensure};
pub use ronin_authoring::{
    Batch, Mode, Operation, inspect, journal::Journal, reconcile::reconcile, schema,
};
use serde_json::{Value, json};
use std::{io::Read, path::Path};

pub fn read(batch: &Path) -> Result<Value> {
    const MAX: u64 = 4 << 20;
    let mut data = Vec::new();
    let mut input: Box<dyn Read> = if batch == Path::new("-") {
        Box::new(std::io::stdin())
    } else {
        Box::new(std::fs::File::open(batch)?)
    };
    input.by_ref().take(MAX + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= MAX, "E_LIMIT: batch exceeds 4 MiB");
    serde_json::from_slice(&data).context("E_BATCH: expected a JSON object")
}
pub fn parse(value: Value, forge_only: bool) -> Result<Batch> {
    let batch: Batch =
        serde_json::from_value(value).context("E_BATCH: invalid operation, field or envelope")?;
    ensure!(
        !forge_only
            || batch
                .operations
                .iter()
                .all(|op| matches!(op, Operation::Forge(_) | Operation::Bind(_))),
        "E_CAPABILITY: forge apply only accepts Forge and rebuild operations"
    );
    Ok(batch)
}
pub fn apply(root: &Path, mode: Mode, request: Value, forge_only: bool) -> Result<Value> {
    let batch = parse(request, forge_only)?;
    ensure!(
        batch.session_id.is_none(),
        "E_SESSION: select the persistent transport for a live session"
    );
    ronin_authoring::execute(root, mode, &batch, None)
}
pub fn history(root: &Path, mode: Mode, revision: String, id: String) -> Result<Value> {
    let p = ronin_project::load(root)?;
    apply(
        root,
        mode,
        json!({"schema_version":1,"project_id":p.id,"request_id":id,
        "expected_revision":revision,"operations":[]}),
        false,
    )
}
