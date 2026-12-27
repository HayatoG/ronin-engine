//! Patch individual JSON tokens. Never encode the surrounding JSON from Value.
use crate::{MAX_BYTES, borrowed, inspection::has_extensions, validate};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Document<'a> {
    #[serde(borrow)]
    nodes: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct Node<'a> {
    #[serde(borrow)]
    scale: Option<&'a RawValue>,
}

// RawValue is deserialized by borrowing from the input. Verify that range
// explicitly, including identical tokens belonging to different nodes.
fn position(json: &[u8], token: &str) -> Result<usize> {
    let start = (token.as_ptr() as usize)
        .checked_sub(json.as_ptr() as usize)
        .context("E_PRESERVATION: detached token")?;
    ensure!(
        json.get(start..)
            .is_some_and(|s| s.starts_with(token.as_bytes())),
        "E_PRESERVATION: unexpected token"
    );
    Ok(start)
}

/// Apply final local scales to caller-selected nodes. The caller is responsible
/// for assessing eligibility and holding the expected project revision.
/// No file is created. The returned GLB has been reopened and compared.
pub fn rewrite_scales(bytes: &[u8], scales: &BTreeMap<usize, [f32; 3]>) -> Result<Vec<u8>> {
    let (mut expected, raw) = borrowed(bytes)?;
    ensure!(
        !raw.extra_chunks,
        "E_OPAQUE_CHUNK: cannot rewrite opaque chunks"
    );
    ensure!(
        !has_extensions(&expected),
        "E_UNSUPPORTED_EXTENSION: cannot prove preservation"
    );
    validate(&expected, raw.bin)?;
    if scales.is_empty() {
        return Ok(bytes.to_vec());
    }

    let document: Document<'_> = serde_json::from_slice(raw.json)?;
    let mut out = Vec::with_capacity(bytes.len());
    // The JSON payload always follows the 12-byte header and its 8-byte prefix.
    const START: usize = 20;
    out.extend_from_slice(&bytes[..START]);
    let mut cursor = 0;
    for (&i, scale) in scales {
        ensure!(
            scale.iter().all(|&x| x.is_finite() && x > 0.),
            "E_INVALID_SCALE: /nodes/{i}"
        );
        let node = document
            .nodes
            .get(i)
            .context("E_REFERENCE: missing scale target")?
            .get();
        let target = &mut expected["nodes"][i];
        ensure!(
            target.get("matrix").is_none(),
            "E_MATRIX_TARGET: /nodes/{i}"
        );
        let patch: Node<'_> = serde_json::from_str(node)?;
        let encoded = serde_json::to_vec(scale)?;
        if let Some(old) = patch.scale {
            let previous = serde_json::from_str::<[f32; 3]>(old.get())?;
            ensure!(
                previous.iter().all(|&x| x.is_finite() && x > 0.),
                "E_INVALID_SCALE: /nodes/{i}"
            );
            let start = position(raw.json, old.get())?;
            out.extend_from_slice(&raw.json[cursor..start]);
            cursor = start + old.get().len();
        } else {
            let end = position(raw.json, node)? + node.len() - 1;
            out.extend_from_slice(&raw.json[cursor..end]);
            if !target
                .as_object()
                .context("E_FORMAT: expected node")?
                .is_empty()
            {
                out.push(b',');
            }
            out.extend_from_slice(br#""scale":"#);
            cursor = end;
        }
        out.extend_from_slice(&encoded);
        target["scale"] = serde_json::from_slice(&encoded)?;
    }

    // Only the alignment suffix can change. Do not touch any member spelling,
    // whitespace between tokens, or even the BIN chunk header and padding.
    let mut end = raw.json.len();
    while end > cursor && end > raw.json.len().saturating_sub(3) && raw.json[end - 1] == b' ' {
        end -= 1;
    }
    out.extend_from_slice(&raw.json[cursor..end]);
    out.resize(out.len().next_multiple_of(4), b' ');
    let json_length = u32::try_from(out.len() - START)?;
    let suffix = &bytes[START + raw.json.len()..];
    let size = out
        .len()
        .checked_add(suffix.len())
        .filter(|&n| n <= MAX_BYTES)
        .context("E_LIMIT: edited GLB exceeds 256 MiB")?;
    out.reserve_exact(suffix.len());
    out.extend_from_slice(suffix);
    out[8..12].copy_from_slice(&u32::try_from(size)?.to_le_bytes());
    out[12..16].copy_from_slice(&json_length.to_le_bytes());

    let (actual, written) = borrowed(&out)?;
    validate(&actual, written.bin)?;
    ensure!(
        actual == expected && written.bin == raw.bin,
        "E_PRESERVATION: edits outside permitted paths"
    );
    Ok(out)
}
