//! GLB container checks. The caller retains the original bytes for exact copies.
pub mod inspection;

use anyhow::{Context, Result, ensure};
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

pub const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_VALUES: usize = 2_000_000;
const MAX_CHUNKS: usize = 1024;

/// The JSON and BIN slices include padding. Extra chunks stay in the source.
#[derive(Debug)]
pub struct RawGlb<'a> {
    pub json: &'a [u8],
    pub bin: &'a [u8],
    pub extra_chunks: bool,
}

fn u32_le(bytes: &[u8]) -> Result<usize> {
    Ok(u32::from_le_bytes(bytes.try_into()?) as usize)
}

pub fn split(bytes: &[u8]) -> Result<RawGlb<'_>> {
    ensure!(bytes.len() <= MAX_BYTES, "E_LIMIT: GLB exceeds 256 MiB");
    let head = bytes.get(..12).context("E_HEADER: truncated GLB")?;
    ensure!(
        &head[..4] == b"glTF" && u32_le(&head[4..8])? == 2,
        "E_HEADER: expected GLB 2"
    );
    ensure!(
        u32_le(&head[8..])? == bytes.len(),
        "E_HEADER: length mismatch"
    );

    let mut rest = &bytes[12..];
    let mut json = None;
    let mut bin = None;
    let mut count = 0;
    let mut extra_chunks = false;
    while !rest.is_empty() {
        count += 1;
        ensure!(count <= MAX_CHUNKS, "E_LIMIT: too many chunks");
        let head = rest.get(..8).context("E_CHUNK: truncated header")?;
        let len = u32_le(&head[..4])?;
        ensure!(len.is_multiple_of(4), "E_CHUNK: invalid alignment");
        let (payload, next) = rest[8..]
            .split_at_checked(len)
            .context("E_CHUNK: overrun")?;
        match &head[4..] {
            b"JSON" => {
                ensure!(count == 1, "E_CHUNK: JSON must occur once, first");
                json = Some(payload);
            }
            b"BIN\0" => {
                ensure!(count == 2, "E_CHUNK: BIN must occur once, second");
                bin = Some(payload);
            }
            _ => {
                ensure!(count > 1, "E_CHUNK: expected JSON first");
                extra_chunks = true;
            }
        }
        rest = next;
    }
    Ok(RawGlb {
        json: json.context("E_CHUNK: missing JSON")?,
        bin: bin.unwrap_or_default(),
        extra_chunks,
    })
}

/// Read GLB without discarding unrecognized JSON members. This checks the
/// container and embedded buffer only, not the validity of a glTF scene.
pub fn parse(bytes: &[u8]) -> Result<(Value, Vec<u8>)> {
    let (doc, raw) = borrowed(bytes)?;
    Ok((doc, raw.bin.to_vec()))
}

/// Retain a slice into the immutable source, even for large embedded images.
pub fn borrowed(bytes: &[u8]) -> Result<(Value, RawGlb<'_>)> {
    let raw = split(bytes)?;
    let doc = parse_json(raw.json)?;
    ensure!(
        doc.pointer("/asset/version").and_then(Value::as_str) == Some("2.0"),
        "E_VERSION: expected glTF 2.0"
    );
    if let Some(min) = doc.pointer("/asset/minVersion") {
        ensure!(min == "2.0", "E_VERSION: unsupported minimum glTF version");
    }
    if let Some(buffer) = doc.pointer("/buffers/0").filter(|b| b.get("uri").is_none()) {
        let len = buffer["byteLength"]
            .as_u64()
            .context("E_BIN: missing byteLength")?;
        let len = usize::try_from(len)?;
        ensure!(
            len > 0 && len <= raw.bin.len() && raw.bin.len() - len <= 3,
            "E_BIN: invalid byteLength"
        );
        ensure!(
            raw.bin[len..].iter().all(|&b| b == 0),
            "E_BIN: invalid padding"
        );
    }
    Ok((doc, raw))
}

/// Reject duplicate keys even in nested extension payloads. Keep serde_json's
/// recursion guard and limit the number of allocations for compact arrays.
pub fn parse_json(bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= MAX_BYTES, "E_LIMIT: JSON exceeds 256 MiB");
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let mut left = MAX_VALUES;
    let value = Json(&mut left).deserialize(&mut de)?;
    de.end()?;
    Ok(value)
}

struct Json<'a>(&'a mut usize);

impl<'de> DeserializeSeed<'de> for Json<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Value, D::Error> {
        if *self.0 == 0 {
            return Err(D::Error::custom("E_LIMIT: too many JSON values"));
        }
        *self.0 -= 1;
        de.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Json<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value with unique object keys")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut obj = Map::new();
        while let Some(k) = map.next_key::<String>()? {
            if obj.contains_key(&k) {
                return Err(A::Error::custom("E_DUPLICATE_KEY: repeated JSON key"));
            }
            obj.insert(k, map.next_value_seed(Json(self.0))?);
        }
        Ok(Value::Object(obj))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(v) = seq.next_element_seed(Json(self.0))? {
            items.push(v);
        }
        Ok(Value::Array(items))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }
}

mod validate;
pub use validate::{Accessor, accessor, validate};

mod rewrite;
pub use rewrite::rewrite_scales;

mod encode;
pub use encode::encode;
