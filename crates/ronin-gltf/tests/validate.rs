use ronin_gltf::{accessor, validate};
use serde_json::{Value, json};

fn scene() -> (Value, Vec<u8>) {
    let mut bin = vec![0; 4];
    for x in [0f32, 1., 2.] {
        bin.extend([1, 2, 3, 255]);
        bin.extend(x.to_le_bytes());
        bin.extend([0; 8]);
    }
    bin.extend([0, 1, 2, 0]);
    let doc = json!({
        "asset":{"version":"2.0"},
        "extensionsUsed":["RONIN_probe"],"extensions":{"RONIN_probe":{"unknown":true}},
        "buffers":[{"byteLength":55}],
        "bufferViews":[{"buffer":0,"byteOffset":4,"byteLength":48,"byteStride":16},{"buffer":0,"byteOffset":52,"byteLength":3}],
        "accessors":[
            {"bufferView":0,"byteOffset":4,"count":3,"type":"VEC3","componentType":5126,"min":[0,0,0],"max":[2,0,0]},
            {"bufferView":0,"count":3,"type":"VEC4","componentType":5121,"normalized":true},
            {"bufferView":1,"count":3,"type":"SCALAR","componentType":5121}
        ],
        "nodes":[{"children":[1]},{"mesh":0}],
        "scenes":[{"nodes":[0]}],"scene":0,
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"COLOR_0":1}},{"attributes":{"POSITION":0},"indices":2}]}]
    });
    (doc, bin)
}

#[test]
fn interleaved_offsets_mixed_indexing_and_opaque_extension() {
    let (doc, bin) = scene();
    validate(&doc, &bin).unwrap();
    let pos = accessor(&doc, &bin, 0).unwrap();
    assert_eq!(pos.rows().len(), 3);
    for (i, row) in pos.rows().enumerate() {
        assert_eq!(row.len(), 12);
        assert_eq!(&row[..4], (i as f32).to_le_bytes());
    }
    let color = accessor(&doc, &bin, 1).unwrap();
    assert!(color.normalized && color.rows().all(|row| row == [1, 2, 3, 255]));
}

#[test]
fn rejects_dangling_references_ranges_and_nonfinite_data() {
    let (source, bytes) = scene();
    for (path, bad) in [
        ("/nodes/0/children/0", json!(999)),
        ("/nodes/1/mesh", json!(-1)),
        ("/meshes/0/primitives/0/attributes/POSITION", json!(99)),
        ("/scenes/0/nodes/0", json!(1)),
        ("/scene", json!(2)),
        ("/bufferViews/0/byteStride", json!(9)),
        ("/bufferViews/1/byteLength", json!(4)),
        ("/accessors/0/count", json!(0)),
        ("/accessors/0/count", json!(u64::MAX)),
        ("/accessors/0/byteOffset", json!(u64::MAX - 3)),
        ("/accessors/0/byteOffset", json!(8)),
        ("/accessors/0/bufferView", json!(2)),
    ] {
        let mut doc = source.clone();
        *doc.pointer_mut(path).unwrap() = bad;
        assert!(validate(&doc, &bytes).is_err(), "{path}");
    }
    for n in 0..55 {
        assert!(validate(&source, &bytes[..n]).is_err());
    }
    let mut bin = bytes.clone();
    bin[54] = 3;
    assert!(validate(&source, &bin).is_err());
    let mut bin = bytes;
    bin[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(validate(&source, &bin).is_err());
}

#[test]
fn rejects_cycles_depth_and_malformed_trs() {
    let (source, bytes) = scene();
    for node in [
        json!({"children":[0]}),
        json!({"scale":[1,2]}),
        json!({"scale":[0,1,1e100]}),
        json!({"rotation":[0,0,0,0]}),
    ] {
        let mut doc = source.clone();
        doc["nodes"][1] = node;
        assert!(validate(&doc, &bytes).is_err());
    }
    let mut doc = source;
    let mut nodes = vec![json!({})];
    nodes.extend((0..256).map(|i| json!({"children":[i]})));
    doc["nodes"] = json!(nodes);
    doc["scenes"][0]["nodes"][0] = json!(256);
    assert!(
        validate(&doc, &bytes)
            .unwrap_err()
            .to_string()
            .contains("E_LIMIT")
    );
}

#[test]
fn unsupported_data_and_missing_targets_are_explicit() {
    let (source, bytes) = scene();
    for (field, value, error) in [
        (
            "buffers",
            json!([{"uri":"../data.bin","byteLength":55}]),
            "E_EXTERNAL",
        ),
        (
            "images",
            json!([{"uri":"https://example.invalid/img"}]),
            "E_EXTERNAL",
        ),
        (
            "images",
            json!([{"bufferView":1,"mimeType":"image/png"}]),
            "E_IMAGE",
        ),
        ("textures", json!([{"source":9}]), "E_REFERENCE"),
        ("skins", json!([{"joints":[999]}]), "E_REFERENCE"),
        (
            "animations",
            json!([{"samplers":[],"channels":[{"sampler":1}]}]),
            "E_REFERENCE",
        ),
        ("accessors", json!([{"sparse":{}}]), "E_SPARSE"),
        ("extensionsRequired", json!(["RONIN_probe"]), "E_EXTENSION"),
    ] {
        let mut doc = source.clone();
        doc[field] = value;
        let message = validate(&doc, &bytes).unwrap_err().to_string();
        assert!(message.contains(error), "{field} {message}");
    }
}

#[test]
fn checks_dimensions_before_decoding_pixels() {
    use image::ImageEncoder;
    for width in [8192u32, 8193] {
        let mut bin = vec![];
        image::codecs::png::PngEncoder::new(&mut bin)
            .write_image(
                &vec![0; width as usize],
                width,
                1,
                image::ExtendedColorType::L8,
            )
            .unwrap();
        let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":bin.len()}],"bufferViews":[{"buffer":0,"byteLength":bin.len()}],"images":[{"bufferView":0,"mimeType":"image/png"}]});
        assert_eq!(validate(&doc, &bin).is_ok(), width == 8192);
    }
}
