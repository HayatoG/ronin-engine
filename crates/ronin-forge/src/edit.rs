//! Strict edits operate only on local transforms. The returned map is a
//! private candidate, with one final scale per explicitly selected node.
use crate::SourceAsset;
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditBatch {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    #[schemars(length(min = 1))]
    pub expected_revision: String,
    #[schemars(regex(pattern = "^strict$"))]
    pub policy: String,
    #[schemars(length(min = 1, max = 256))]
    pub operations: Vec<Operation>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Operation {
    /// Component-wise, dimensionless scaling about the existing local origin.
    #[serde(rename = "node.scale_local")]
    ScaleLocal {
        /// Stable node ID or a unique name in this revision.
        #[schemars(length(min = 1))]
        target: String,
        /// Three positive finite factors, in X, Y, Z order.
        #[schemars(extend("items" = {"type":"number", "exclusiveMinimum":0, "maximum":f32::MAX}))]
        factor: [f32; 3],
        pivot: Pivot,
        scope: Scope,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pivot {
    LocalOrigin,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Instance,
}

impl Operation {
    pub fn scale_local(target: impl Into<String>, factor: [f32; 3]) -> Self {
        Self::ScaleLocal {
            target: target.into(),
            factor,
            pivot: Pivot::LocalOrigin,
            scope: Scope::Instance,
        }
    }
}

fn validate_operations(operations: &[Operation]) -> Result<()> {
    ensure!(!operations.is_empty(), "E_CONTRACT: empty operation list");
    ensure!(
        operations.len() <= 256,
        "E_LIMIT: at most 256 operations per batch"
    );
    for (i, op) in operations.iter().enumerate() {
        let Operation::ScaleLocal { target, factor, .. } = op;
        ensure!(
            !target.trim().is_empty(),
            "E_CONTRACT: empty target at operation {i}"
        );
        ensure!(
            factor.iter().all(|v| v.is_finite() && *v > 0.),
            "E_INVALID_SCALE: expected positive finite factors at operation {i}"
        );
    }
    Ok(())
}

impl EditBatch {
    pub fn validate(&self, revision: &str) -> Result<()> {
        ensure!(
            self.schema_version == 1 && self.policy == "strict",
            "E_CONTRACT: expected v1 strict edit"
        );
        ensure!(
            !self.expected_revision.is_empty() && self.expected_revision == revision,
            "E_REVISION_CONFLICT: refresh inspection and replan"
        );
        validate_operations(&self.operations)
    }
}

/// Exact IDs take priority over untrusted names. Resolve all matching names
/// before testing eligibility so an ineligible namesake cannot be hidden.
fn resolve(source: &SourceAsset, nodes: &[Value], target: &str, op: usize) -> Result<usize> {
    let idx = if let Some(idx) = nodes.iter().position(|n| n["id"] == target) {
        idx
    } else {
        let mut matches = nodes.iter().enumerate().filter(|(i, node)| {
            node["name"] == target
                || source.json()["nodes"][*i]["extras"]["merged_regions"]
                    .as_array()
                    .is_some_and(|names| names.iter().any(|v| v == target))
        });
        let Some((idx, first)) = matches.next() else {
            bail!("E_SELECTION: missing target at operation {op}");
        };
        if let Some((_, second)) = matches.next() {
            let mut ids = vec![&first["id"], &second["id"]];
            ids.extend(matches.map(|(_, n)| &n["id"]));
            bail!("E_AMBIGUOUS_SELECTION: {}", serde_json::to_string(&ids)?);
        }
        idx
    };
    let node = &nodes[idx];
    if node["eligible"] != true {
        let code = node["reason"].as_str().unwrap_or("E_SELECTION");
        let id = &node["id"];
        bail!("{code}: operation {op}, node {id}, select a rigid leaf by ID");
    }
    Ok(idx)
}

pub fn scales(source: &SourceAsset, operations: &[Operation]) -> Result<BTreeMap<usize, [f32; 3]>> {
    validate_operations(operations)?;
    let info = source.inspection()?;
    ensure!(
        info["exact_only"] != true,
        "E_UNSUPPORTED_EXTENSION: only exact copying available"
    );
    let nodes = info["nodes"]
        .as_array()
        .context("E_INTERNAL: missing inspected nodes")?;
    let mut result = BTreeMap::new();
    for (i, operation) in operations.iter().enumerate() {
        let Operation::ScaleLocal {
            target,
            factor,
            pivot: Pivot::LocalOrigin,
            scope: Scope::Instance,
        } = operation;
        let idx = resolve(source, nodes, target, i)?;
        let mut scale = match result.get(&idx) {
            Some(previous) => *previous,
            None => match source.json()["nodes"][idx].get("scale") {
                None => [1.; 3],
                Some(raw) => serde_json::from_value::<[f32; 3]>(raw.clone())
                    .context("E_INVALID_SCALE: expected local VEC3")?,
            },
        };
        for (s, f) in scale.iter_mut().zip(factor) {
            *s *= *f;
            ensure!(
                s.is_finite() && *s > 0.,
                "E_INVALID_SCALE: unrepresentable result at operation {i}"
            );
        }
        result.insert(idx, scale);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture(name: &str) -> Result<SourceAsset> {
        SourceAsset::parse(ronin_fixtures::generate()?.remove(name).unwrap())
    }
    fn scale(name: &str) -> Operation {
        Operation::scale_local(name, [1.15; 3])
    }

    #[test]
    fn composes_per_axis_on_one_instance_without_writing() -> Result<()> {
        let source = fixture("hero.glb")?;
        let info = source.inspect()?;
        let id = info["nodes"][3]["id"].as_str().unwrap();
        let changes = scales(
            &source,
            &[scale("Helmet"), Operation::scale_local(id, [2., 1., 0.5])],
        )?;
        assert_eq!(changes, BTreeMap::from([(3, [2.3, 1.15, 0.575])]));
        assert_eq!(
            scales(&source, &[scale("Spare")])?,
            BTreeMap::from([(4, [1.15; 3])])
        );
        assert_eq!(info, source.inspect()?);
        assert_eq!(crate::hash(source.bytes()), source.hash());
        Ok(())
    }

    #[test]
    fn ambiguous_names_list_all_ids_and_explicit_ids_remain_usable() -> Result<()> {
        let source = fixture("duplicate-names.glb")?;
        let err = scales(&source, &[scale("Helmet")]).unwrap_err().to_string();
        let ids: Vec<String> =
            serde_json::from_str(err.strip_prefix("E_AMBIGUOUS_SELECTION: ").unwrap())?;
        let info = source.inspect()?;
        assert_eq!(
            json!(ids),
            json!([info["nodes"][3]["id"], info["nodes"][4]["id"]])
        );
        assert_eq!(
            scales(&source, &[scale(&ids[1])])?,
            BTreeMap::from([(4, [1.15; 3])])
        );
        Ok(())
    }

    #[test]
    fn unsafe_or_invalid_second_target_discards_batch() -> Result<()> {
        let source = fixture("hero.glb")?;
        let old = source.json().clone();
        let err = scales(&source, &[scale("Helmet"), scale("Body")])
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("E_SKINNED_EDIT_UNSUPPORTED: operation 1"));
        assert_eq!(source.json(), &old);
        let merged = fixture("helmet-merged.glb")?;
        for target in ["Helmet", "Body"] {
            let err = scales(&merged, &[scale(target)]).unwrap_err().to_string();
            assert!(err.starts_with("E_SELECTION_REQUIRES_REGION:"));
        }
        assert!(scales(&fixture("unknown-extension.glb")?, &[scale("Helmet")]).is_err());
        Ok(())
    }

    #[test]
    fn batch_contract_rejects_invalid_numbers_versions_and_unknown_fields() -> Result<()> {
        let mut v = json!({"schema_version":1,"expected_revision":"r","policy":"strict","operations":[{
            "op":"node.scale_local","target":"Helmet","factor":[1,2,3],"pivot":"local_origin","scope":"instance"
        }]});
        let mut batch: EditBatch = serde_json::from_value(v.clone())?;
        batch.validate("r")?;
        assert!(
            batch
                .validate("old")
                .unwrap_err()
                .to_string()
                .starts_with("E_REVISION_CONFLICT")
        );
        batch.schema_version = 2;
        assert!(batch.validate("r").is_err());
        batch.schema_version = 1;
        batch.policy = "derived".into();
        assert!(batch.validate("r").is_err());
        batch.policy = "strict".into();
        for ops in [vec![], vec![scale("Helmet"); 257]] {
            batch.operations = ops;
            assert!(batch.validate("r").is_err());
        }
        let source = fixture("hero.glb")?;
        for n in [
            0.,
            -1.,
            f32::NAN,
            f32::INFINITY,
            f32::MAX,
            f32::from_bits(1),
        ] {
            let op = Operation::scale_local("Helmet", [n; 3]);
            assert!(scales(&source, &[op.clone(), op]).is_err());
        }
        for (key, value) in [
            ("scope", "all_instances"),
            ("pivot", "world"),
            ("unknown", "x"),
            ("op", "other"),
        ] {
            let mut bad = v.clone();
            bad["operations"][0][key] = json!(value);
            assert!(serde_json::from_value::<EditBatch>(bad).is_err());
        }
        v["override"] = json!(true);
        assert!(serde_json::from_value::<EditBatch>(v).is_err());
        Ok(())
    }
}
