use ronin_gltf::{parse, parse_json, split};
use serde_json::Value;

fn glb(doc: &[u8], rest: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut bytes = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
    let mut padded = doc.to_vec();
    padded.resize(doc.len().next_multiple_of(4), b' ');
    for (kind, payload) in std::iter::once((b"JSON", padded.as_slice())).chain(rest.iter().copied())
    {
        bytes.extend((payload.len() as u32).to_le_bytes());
        bytes.extend(kind);
        bytes.extend(payload);
    }
    let length = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&length.to_le_bytes());
    bytes
}

const DOC: &[u8] = br#"{
  "asset":{"version":"2.0"},
  "buffers":[{"byteLength":3}],
  "extras":{"units":"m","keep":[null,1.5,false]},
  "extensionsUsed":["RONIN_probe"],
  "extensions":{"RONIN_probe":{"id":987}},
  "unrecognizedProperty":42
}"#;
const BIN: &[u8] = &[3, 7, 11, 0];

#[test]
fn typed_roundtrip_loses_unrecognized_metadata() {
    let bytes = glb(DOC, &[(b"BIN\0", BIN), (b"TEST", b"abcd")]);
    let raw = split(&bytes).unwrap();
    assert!(raw.extra_chunks);
    assert_eq!(&raw.json[..DOC.len()], DOC);
    assert_eq!(raw.bin, BIN);
    let (source, bin) = parse(&bytes).unwrap();
    assert_eq!(source, serde_json::from_slice::<Value>(DOC).unwrap());
    assert_eq!(bin, BIN);

    let typed: gltf_json::Root = serde_json::from_slice(raw.json).unwrap();
    let written = serde_json::to_vec(&typed).unwrap();
    let out: Value = serde_json::from_slice(&written).unwrap();
    assert_eq!(out["extras"], source["extras"]);
    assert_eq!(source["extensions"]["RONIN_probe"]["id"], 987);
    assert!(out.pointer("/extensions/RONIN_probe").is_none());
    assert!(out.get("unrecognizedProperty").is_none());
    assert_ne!(written, raw.json);
    assert_ne!(out, source);
    assert_ne!(glb(&written, &[(b"BIN\0", BIN), (b"TEST", b"abcd")]), bytes);
}

#[test]
fn rejects_truncation_alignment_type_and_order_errors() {
    let bytes = glb(DOC, &[(b"BIN\0", BIN)]);
    for len in 0..bytes.len() {
        assert!(parse(&bytes[..len]).is_err());
    }
    for (offset, value) in [(0, 0u32), (4, 1), (12, 1), (12, u32::MAX - 3), (16, 0)] {
        let mut damaged = bytes.clone();
        damaged[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(parse(&damaged).is_err());
    }
    assert!(parse(&glb(DOC, &[(b"JSON", b"{}  ")])).is_err());
    assert!(parse(&glb(DOC, &[(b"BIN\0", BIN), (b"BIN\0", BIN)])).is_err());
    assert!(parse(&glb(DOC, &[(b"TEST", BIN), (b"BIN\0", BIN)])).is_err());
}

#[test]
fn rejects_invalid_buffers_versions_and_padding() {
    assert!(parse(&glb(DOC, &[])).is_err());
    assert!(parse(&glb(DOC, &[(b"BIN\0", b"1234")])).is_err());
    assert!(parse(&glb(DOC, &[(b"BIN\0", &[0; 8])])).is_err());
    assert!(parse(&glb(br#"{"asset":{"version":"1.0"}}"#, &[])).is_err());
    assert!(parse(&glb(br#"{"asset":{"version":"2.0"}}"#, &[])).is_ok());
}

#[test]
fn rejects_duplicate_keys_depth_and_trailing_data() {
    for bad in [
        r#"{"a":1,"a":2}"#,
        r#"[{"extra":{"x":false,"\u0078":true}}]"#,
    ] {
        assert!(
            parse_json(bad.as_bytes())
                .unwrap_err()
                .to_string()
                .contains("E_DUPLICATE_KEY")
        );
    }
    assert!(parse_json(&[b'['; 1024]).is_err());
    assert!(parse_json(b"{}[]").is_err());
    assert!(parse_json(b"1e999").is_err());
    assert!(split(&glb(DOC, &[(b"TEST", b"".as_slice()); 1024])).is_err());
}
