//! Canonical JSON projection of an authoritative, serializable simulation state.
//! The caller selects gameplay fields and supplies deterministic sequence order.
//! Objects sort by key. Exact integral floats in the JSON safe integer range
//! share the integer representation, including both spellings of zero.
use serde::{
    Serialize, Serializer,
    ser::{self, Error as _},
};
use serde_json::{Error, Map, Value};
type Result<T> = std::result::Result<T, Error>;

/// BLAKE3 over compact canonical JSON. Reject unsupported map keys, duplicate
/// keys and non-finite floats before JSON can silently turn them into null.
pub fn digest<T: Serialize + ?Sized>(value: &T) -> anyhow::Result<String> {
    let mut normalized = value.serialize(Canonical(0))?;
    normalized.sort_all_objects();
    let mut hash = blake3::Hasher::new();
    serde_json::to_writer(&mut hash, &normalized)?;
    Ok(hash.finalize().to_hex().to_string())
}

/// Precompute the serialized first entry of a two-element tuple. The depth
/// and separators exactly match digest(&(first, second)). This only caches
/// the public JSON projection, never simulation data that must be restored.
pub struct PairPrefix(blake3::Hasher);

impl PairPrefix {
    pub fn new<T: Serialize + ?Sized>(first: &T) -> anyhow::Result<Self> {
        let mut first = first.serialize(Canonical(1))?;
        first.sort_all_objects();
        let mut h = blake3::Hasher::new();
        h.update(b"[");
        serde_json::to_writer(&mut h, &first)?;
        h.update(b",");
        Ok(Self(h))
    }

    pub fn with_str(&self, second: &str) -> anyhow::Result<String> {
        let mut h = self.0.clone();
        serde_json::to_writer(&mut h, second)?;
        h.update(b"]");
        Ok(h.finalize().to_hex().to_string())
    }
}

#[test]
fn cached_tuple_prefix_keeps_canonical_bytes() -> anyhow::Result<()> {
    for data in [
        serde_json::json!({"b":-0.0,"a":[1.0,2.25,"á"]}),
        serde_json::json!(vec![1.5; 1024]),
        Value::Null,
    ] {
        let prefix = PairPrefix::new(&data)?;
        for payload in ["abc", "", r#"目 "x" [a/b]"#] {
            assert_eq!(prefix.with_str(payload)?, digest(&(&data, payload))?);
        }
    }
    assert!(PairPrefix::new(&[f32::NAN]).is_err());
    Ok(())
}

// Inspect floats while traversing the original values. A validation pass over
// serde_json::to_value would be too late to distinguish NaN from None.
#[derive(Clone, Copy)]
struct Canonical(u8);
impl Canonical {
    fn child(self) -> Result<Self> {
        if self.0 >= 128 {
            return Err(Error::custom("E_LIMIT: digest nesting exceeds 128"));
        }
        Ok(Self(self.0 + 1))
    }
}

macro_rules! scalar {
    ($method:ident,$ty:ty) => {
        fn $method(self, value: $ty) -> Result<Value> {
            serde_json::value::Serializer.$method(value)
        }
    };
}

impl Serializer for Canonical {
    type Ok = Value;
    type Error = Error;
    type SerializeSeq = Array;
    type SerializeTuple = Array;
    type SerializeTupleStruct = Array;
    type SerializeTupleVariant = Array;
    type SerializeMap = Object;
    type SerializeStruct = Object;
    type SerializeStructVariant = Object;

    scalar!(serialize_bool, bool);
    scalar!(serialize_i8, i8);
    scalar!(serialize_i16, i16);
    scalar!(serialize_i32, i32);
    scalar!(serialize_i64, i64);
    scalar!(serialize_i128, i128);
    scalar!(serialize_u8, u8);
    scalar!(serialize_u16, u16);
    scalar!(serialize_u32, u32);
    scalar!(serialize_u64, u64);
    scalar!(serialize_u128, u128);
    scalar!(serialize_char, char);
    scalar!(serialize_str, &str);
    scalar!(serialize_bytes, &[u8]);

    fn serialize_f32(self, value: f32) -> Result<Value> {
        self.serialize_f64(f64::from(value))
    }
    fn serialize_f64(self, value: f64) -> Result<Value> {
        if !value.is_finite() {
            return Err(Error::custom("E_NONFINITE: invalid authoritative number"));
        }
        if value.fract() == 0. && value.abs() <= 9_007_199_254_740_991. {
            Ok(Value::from(value as i64))
        } else {
            Ok(Value::from(value))
        }
    }
    fn serialize_none(self) -> Result<Value> {
        Ok(Value::Null)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Value> {
        value.serialize(self.child()?)
    }
    fn serialize_unit(self) -> Result<Value> {
        Ok(Value::Null)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Value> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, name: &'static str) -> Result<Value> {
        self.serialize_str(name)
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<Value> {
        self.serialize_some(value)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        value: &T,
    ) -> Result<Value> {
        Ok(tagged(Some(name), self.serialize_some(value)?))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Array> {
        Ok(Array {
            inner: self.child()?,
            values: Vec::with_capacity(len.unwrap_or_default().min(4096)),
            variant: None,
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<Array> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Array> {
        self.serialize_tuple(len)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        len: usize,
    ) -> Result<Array> {
        Ok(Array {
            variant: Some(name),
            ..self.serialize_tuple(len)?
        })
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Object> {
        Ok(Object {
            inner: self.child()?,
            values: Map::new(),
            pending: None,
            variant: None,
        })
    }
    fn serialize_struct(self, _: &'static str, len: usize) -> Result<Object> {
        self.serialize_map(Some(len))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        len: usize,
    ) -> Result<Object> {
        Ok(Object {
            variant: Some(name),
            ..self.serialize_map(Some(len))?
        })
    }
}

fn tagged(name: Option<&str>, value: Value) -> Value {
    if let Some(name) = name {
        Value::Object(Map::from_iter([(name.to_owned(), value)]))
    } else {
        value
    }
}

struct Array {
    inner: Canonical,
    values: Vec<Value>,
    variant: Option<&'static str>,
}

macro_rules! sequence {
    ($kind:ident,$method:ident) => {
        impl ser::$kind for Array {
            type Ok = Value;
            type Error = Error;
            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
                self.values.push(value.serialize(self.inner)?);
                Ok(())
            }
            fn end(self) -> Result<Value> {
                Ok(tagged(self.variant, Value::Array(self.values)))
            }
        }
    };
}
sequence!(SerializeSeq, serialize_element);
sequence!(SerializeTuple, serialize_element);
sequence!(SerializeTupleStruct, serialize_field);
sequence!(SerializeTupleVariant, serialize_field);

struct Object {
    inner: Canonical,
    values: Map<String, Value>,
    pending: Option<String>,
    variant: Option<&'static str>,
}
impl Object {
    fn field<T: Serialize + ?Sized>(&mut self, key: String, value: &T) -> Result<()> {
        let val = value.serialize(self.inner)?;
        if self.values.insert(key, val).is_some() {
            return Err(Error::custom("E_DUPLICATE_KEY: ambiguous digest field"));
        }
        Ok(())
    }
    fn finish(self) -> Result<Value> {
        if self.pending.is_some() {
            return Err(Error::custom("E_DIGEST: missing map value"));
        }
        Ok(tagged(self.variant, Value::Object(self.values)))
    }
}
impl ser::SerializeMap for Object {
    type Ok = Value;
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<()> {
        if self.pending.is_some() {
            return Err(Error::custom("E_DIGEST: unpaired map key"));
        }
        let text = match key.serialize(self.inner)? {
            Value::String(s) => s,
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            _ => return Err(Error::custom("E_DIGEST: non-scalar map key")),
        };
        self.pending = Some(text);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        let key = self
            .pending
            .take()
            .ok_or_else(|| Error::custom("E_DIGEST: missing map key"))?;
        self.field(key, value)
    }
    fn end(self) -> Result<Value> {
        self.finish()
    }
}
macro_rules! object {
    ($kind:ident) => {
        impl ser::$kind for Object {
            type Ok = Value;
            type Error = Error;
            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                key: &'static str,
                value: &T,
            ) -> Result<()> {
                self.field(key.to_owned(), value)
            }
            fn end(self) -> Result<Value> {
                self.finish()
            }
        }
    };
}
object!(SerializeStruct);
object!(SerializeStructVariant);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputFrame, SeededRng};
    use serde_json::json;
    use std::collections::{BTreeMap, HashMap};

    #[test]
    fn sorted_objects_normalized_numbers_and_preserved_array_order() -> anyhow::Result<()> {
        let mut map = HashMap::new();
        map.insert("z", json!([1., -0.0, null]));
        map.insert("a", json!({"b":true,"a":0.25}));
        let canonical = br#"{"a":{"a":0.25,"b":true},"z":[1,0,null]}"#;
        assert_eq!(digest(&map)?, blake3::hash(canonical).to_hex().to_string());
        assert_eq!(
            digest(&map)?,
            digest(&serde_json::from_slice::<Value>(canonical)?)?
        );
        assert_eq!(digest(&[0f32, -0.0])?, digest(&[0., 0.])?);
        assert_ne!(digest(&[1, 2])?, digest(&[2, 1])?);
        assert_ne!(digest(&u64::MAX)?, digest(&(u64::MAX - 1))?);
        Ok(())
    }
    #[test]
    fn invalid_numbers_are_never_coerced_to_null() {
        #[derive(Serialize)]
        enum Payload {
            Row(Option<[f64; 2]>),
            Tuple(u64, f32),
            Named { amount: f64 },
        }
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let state = BTreeMap::from([("entity", vec![Payload::Row(Some([0., x]))])]);
            assert!(
                digest(&state)
                    .unwrap_err()
                    .to_string()
                    .contains("E_NONFINITE")
            );
            assert!(digest(&Payload::Tuple(3, x as f32)).is_err());
            assert!(digest(&Payload::Named { amount: x }).is_err());
        }
        assert!(digest(&Payload::Row(None)).is_ok());
    }
    #[test]
    fn stream_state_and_tick_input_affect_the_digest() -> anyhow::Result<()> {
        let mut rng = SeededRng::new(42, "loot");
        let mut frame = InputFrame::default();
        let original = digest(&(12, &rng, &frame))?;
        rng.next_u64();
        let after = digest(&(12, &rng, &frame))?;
        assert_ne!(original, after);
        frame.held.insert("jump".into());
        assert_ne!(after, digest(&(12, &rng, &frame))?);
        Ok(())
    }
}
