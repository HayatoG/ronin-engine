//! Independent strict comparison. No writer or edit planner runs here.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json, value::RawValue};
use std::collections::{BTreeMap, BTreeSet};

fn member(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

// Both trees already passed the bounded parser with duplicate-key checks.
// Compare protected leaves as original tokens, even if two different decimal
// literals in extras would round to the same f64. Skip byte-identical subtrees.
fn compare_tree(
    old: &RawValue,
    new: &RawValue,
    path: &str,
    allowed: &BTreeSet<String>,
) -> Result<()> {
    if old.get() == new.get() || allowed.contains(path) {
        return Ok(());
    }
    match (old.get().as_bytes()[0], new.get().as_bytes()[0]) {
        (b'{', b'{') => {
            let left: BTreeMap<String, &RawValue> = serde_json::from_str(old.get())?;
            let right: BTreeMap<String, &RawValue> = serde_json::from_str(new.get())?;
            for (name, value) in &left {
                let child = member(path, name);
                let actual = right
                    .get(name)
                    .with_context(|| format!("E_PRESERVATION: {child} removed"))?;
                compare_tree(value, actual, &child, allowed)?;
            }
            for name in right.keys().filter(|name| !left.contains_key(*name)) {
                let child = member(path, name);
                ensure!(allowed.contains(&child), "E_PRESERVATION: {child} added");
            }
        }
        (b'[', b'[') => {
            let left: Vec<&RawValue> = serde_json::from_str(old.get())?;
            let right: Vec<&RawValue> = serde_json::from_str(new.get())?;
            for (i, (value, actual)) in left.iter().zip(&right).enumerate() {
                compare_tree(value, actual, &format!("{path}/{i}"), allowed)?;
            }
            ensure!(
                left.len() == right.len(),
                "E_PRESERVATION: {path}/{} array length changed",
                left.len().min(right.len())
            );
        }
        _ => bail!("E_PRESERVATION: {path} changed"),
    }
    Ok(())
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

// Trace a byte back to a specific element even for offset or interleaved
// accessors. A stride gap does not belong to that attribute.
fn byte_path(doc: &Value, info: &Value, bin: &[u8], offset: usize) -> String {
    let mut fallback = format!("/BIN/{offset}");
    for (i, view) in list(&doc["bufferViews"]).iter().enumerate() {
        let Some(relative) = (offset as u64)
            .checked_sub(view["byteOffset"].as_u64().unwrap_or(0))
            .filter(|&n| n < view["byteLength"].as_u64().unwrap_or(0))
        else {
            continue;
        };
        fallback = format!("/bufferViews/{i} byte {relative}, /BIN/{offset}");
        if let Some(j) = list(&doc["images"])
            .iter()
            .position(|img| img["bufferView"] == i)
        {
            return format!("/images/{j}/bufferView, {fallback}");
        }
        for (j, a) in list(&doc["accessors"])
            .iter()
            .enumerate()
            .filter(|(_, a)| a["bufferView"] == i)
        {
            let Some(pos) = relative.checked_sub(a["byteOffset"].as_u64().unwrap_or(0)) else {
                continue;
            };
            let Ok(accessor) = ronin_gltf::accessor(doc, bin, j) else {
                continue;
            };
            let Some(first) = accessor.rows().next() else {
                continue;
            };
            let width = first.len() as u64;
            let stride = view["byteStride"].as_u64().unwrap_or(width);
            if stride == 0 || pos / stride >= accessor.count as u64 || pos % stride >= width {
                continue;
            }
            let role = info["reverse"]["accessors"][j][0]
                .as_str()
                .map(|p| format!("{p}, "))
                .unwrap_or_default();
            return format!(
                "{role}/accessors/{j} element {} byte {}, {fallback}",
                pos / stride,
                pos % stride
            );
        }
    }
    fallback
}

fn verify_reader(label: &str, bytes: &[u8], doc: &Value, bin: &[u8]) -> Result<()> {
    ronin_gltf::validate(doc, bin)
        .with_context(|| format!("E_PRESERVATION: /{label}/profile invalid"))?;
    gltf::Gltf::from_slice(bytes)
        .with_context(|| format!("E_PRESERVATION: /{label}/gltf invalid"))?;
    Ok(())
}

/// Verify an exact set of *final* scales on eligible nodes. No tolerances
/// apply to unchanged binary data, references or JSON attributes.
pub fn compare(before: &[u8], after: &[u8], allowed: &BTreeMap<usize, [f32; 3]>) -> Result<Value> {
    let (source, original) =
        ronin_gltf::borrowed(before).context("E_PRESERVATION: /before/GLB invalid")?;
    let output = ronin_gltf::split(after).context("E_PRESERVATION: /after/GLB invalid")?;
    ensure!(
        !original.extra_chunks && !output.extra_chunks,
        "E_PRESERVATION: /chunks opaque data"
    );
    let actual =
        ronin_gltf::parse_json(output.json).context("E_PRESERVATION: /after/JSON invalid")?;
    verify_reader("before", before, &source, original.bin)?;
    let info = ronin_gltf::inspection::inspect(&source, "")
        .context("E_PRESERVATION: /before/nodes invalid")?;
    ensure!(
        info["opaque_extensions"] == false,
        "E_PRESERVATION: /extensionsUsed unsupported"
    );
    let mut whitelist = BTreeSet::new();
    let mut changed = Vec::new();
    for (&i, scale) in allowed {
        let path = format!("/nodes/{i}/scale");
        ensure!(
            info["nodes"][i]["eligible"] == true,
            "E_PRESERVATION: {path} ineligible node"
        );
        ensure!(
            scale.iter().all(|&v| v.is_finite() && v > 0.),
            "E_PRESERVATION: {path} invalid scale"
        );
        // Round trip the expected f32 via its JSON spelling. json!(scale)
        // alone would instead widen each binary f32 to f64 before encoding.
        let expected: Value = serde_json::from_slice(&serde_json::to_vec(scale)?)?;
        ensure!(
            actual.pointer(&path) == Some(&expected),
            "E_PRESERVATION: {path} unexpected or missing scale"
        );
        if source.pointer(&path) != Some(&expected) {
            changed.push(path.clone());
        }
        whitelist.insert(path);
    }
    compare_tree(
        serde_json::from_slice(original.json)?,
        serde_json::from_slice(output.json)?,
        "",
        &whitelist,
    )?;
    if original.bin != output.bin {
        let offset = original
            .bin
            .iter()
            .zip(output.bin)
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| original.bin.len().min(output.bin.len()));
        bail!(
            "E_PRESERVATION: {} changed",
            byte_path(&source, &info, original.bin, offset)
        );
    }
    // Check profile constraints after the comparison so a corrupted image
    // header or invalid reference still gets the precise mutation path.
    verify_reader("after", after, &actual, output.bin)?;
    Ok(
        json!({"ok":true,"changed":changed,"preserved":["BIN","protected JSON","references"],
        "hash_before":crate::hash(before),"hash_after":crate::hash(after),
        "bin_hash":crate::hash(original.bin),"bin_bytes":original.bin.len(),
        "readers":["ronin-gltf","gltf"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hero() -> Result<Vec<u8>> {
        Ok(ronin_fixtures::generate()?.remove("hero.glb").unwrap())
    }

    // Mutate a private test copy without using the production writer.
    fn altered(source: &[u8], edit: impl FnOnce(&mut Value, &mut [u8])) -> Result<Vec<u8>> {
        let (mut doc, mut bin) = ronin_gltf::parse(source)?;
        edit(&mut doc, &mut bin);
        let mut payload = serde_json::to_vec(&doc)?;
        payload.resize(payload.len().next_multiple_of(4), b' ');
        let mut bytes = source[..20].to_vec();
        bytes[12..16].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend(payload);
        bytes.extend((bin.len() as u32).to_le_bytes());
        bytes.extend(b"BIN\0");
        bytes.extend(bin);
        let len = bytes.len() as u32;
        bytes[8..12].copy_from_slice(&len.to_le_bytes());
        Ok(bytes)
    }

    fn rejection(before: &[u8], after: &[u8], path: &str) -> String {
        let error = compare(before, after, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with(&format!("E_PRESERVATION: {path}")),
            "{error}"
        );
        error
    }

    #[test]
    fn whitelist_checks_exact_values_including_insertions() -> Result<()> {
        let before = hero()?;
        let map = BTreeMap::from([(3, [1.15; 3]), (4, [0.5, 1., 2.])]);
        let after = ronin_gltf::rewrite_scales(&before, &map)?;
        let report = compare(&before, &after, &map)?;
        assert_eq!(
            report["changed"],
            json!(["/nodes/3/scale", "/nodes/4/scale"])
        );
        assert_eq!(
            report["bin_hash"],
            crate::hash(ronin_gltf::split(&before)?.bin)
        );
        assert!(compare(&before, &before, &map).is_err());
        let bad = altered(&after, |doc, _| doc["nodes"][3]["scale"][1] = json!(1.151))?;
        let error = compare(&before, &bad, &map).unwrap_err().to_string();
        assert!(error.starts_with("E_PRESERVATION: /nodes/3/scale"));
        assert!(compare(&before, &after, &BTreeMap::from([(2, [1.; 3])])).is_err());
        Ok(())
    }

    #[test]
    fn t07_removed_clip_moved_sibling_and_changed_reference() -> Result<()> {
        let before = hero()?;
        let missing = altered(&before, |doc, _| doc["animations"] = json!([]))?;
        rejection(&before, &missing, "/animations/0");
        let moved = altered(&before, |doc, _| {
            doc["nodes"][4]["translation"][0] = json!(2.0)
        })?;
        rejection(&before, &moved, "/nodes/4/translation/0");
        let reference = altered(&before, |doc, _| doc["skins"][0]["joints"][1] = json!(999))?;
        rejection(&before, &reference, "/skins/0/joints/1");
        let extras = altered(&before, |doc, _| {
            doc["nodes"][4]["extras"] = json!({"unnamed":1})
        })?;
        rejection(&before, &extras, "/nodes/4/extras");
        rejection(&before, &before[..before.len() - 1], "/after/GLB");
        Ok(())
    }

    #[test]
    fn t07_reports_changed_weight_and_image_bytes_before_decoding() -> Result<()> {
        let before = hero()?;
        let bad_weight = altered(&before, |doc, bin| {
            let idx = doc["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"]
                .as_u64()
                .unwrap() as usize;
            let view = doc["accessors"][idx]["bufferView"].as_u64().unwrap() as usize;
            let offset = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
            bin[offset + 19] ^= 1;
        })?;
        let err = rejection(
            &before,
            &bad_weight,
            "/meshes/0/primitives/0/attributes/WEIGHTS_0",
        );
        for item in ["/accessors/", "element 1 byte 3", "/bufferViews/", "/BIN/"] {
            assert!(err.contains(item), "{err}");
        }
        let bad_image = altered(&before, |doc, bin| {
            let view = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
            let offset = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
            bin[offset] ^= 1;
        })?;
        rejection(&before, &bad_image, "/images/0/bufferView");
        Ok(())
    }

    #[test]
    fn interleaved_offsets_trace_only_the_changed_attribute() {
        let doc = json!({"bufferViews":[{"buffer":0,"byteOffset":4,"byteLength":32,"byteStride":16}],
            "accessors":[{"componentType":5126,"count":2,"type":"VEC3","bufferView":0},
                {"componentType":5121,"count":2,"type":"VEC4","bufferView":0,"byteOffset":12}]});
        let info = json!({"reverse":{"accessors":[["/positions"],["/colors"]]}});
        let path = byte_path(&doc, &info, &[0; 36], 34);
        assert!(
            path.starts_with("/colors, /accessors/1 element 1 byte 2"),
            "{path}"
        );
        assert_eq!(byte_path(&doc, &info, &[0; 36], 0), "/BIN/0");
    }

    #[test]
    fn protected_json_keeps_escaped_keys_and_full_precision() -> Result<()> {
        let old = r#"{"a/b~c":[9007199254740992.0]}"#;
        let bad = r#"{"a/b~c":[9007199254740993.0]}"#;
        let error = compare_tree(
            serde_json::from_str(old)?,
            serde_json::from_str(bad)?,
            "",
            &BTreeSet::new(),
        )
        .unwrap_err();
        assert!(error.to_string().starts_with("E_PRESERVATION: /a~1b~0c/0"));
        Ok(())
    }
}
