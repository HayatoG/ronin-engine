use anyhow::Result;
use ronin_asset::{AssetBundle, Material, Mesh, Node, Primitive};
use ronin_gltf::{accessor, borrowed, encode, validate};
use serde_json::json;

fn scene() -> AssetBundle {
    let p = Primitive {
        positions: vec![[-1., -2., 0.], [1., -2., 0.], [0., 3., 0.]],
        normals: vec![[0., 0., 1.]; 3],
        tangents: vec![[1., 0., 0., 1.]; 3],
        uvs: vec![[0., 0.], [1., 0.], [0.5, 1.]],
        indices: vec![0, 1, 2],
        material: Some(0),
    };
    AssetBundle {
        revision: "r001".into(),
        nodes: vec![
            Node {
                id: "wing".into(),
                parent: Some(1),
                mesh: Some(0),
                translation: [2., 0., 0.],
                ..Default::default()
            },
            Node {
                id: "hinge".into(),
                scale: [2., 1., 1.],
                translation: [-1., 0., 0.],
                ..Default::default()
            },
            Node {
                id: "twin".into(),
                mesh: Some(0),
                ..Default::default()
            },
        ],
        meshes: vec![Mesh {
            id: "triangle".into(),
            primitives: vec![p],
        }],
        materials: vec![Material {
            id: "brass".into(),
            metallic: 0.8,
            roughness: 0.25,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn stable_triangle_output_has_one_shared_mesh_and_local_bounds() -> Result<()> {
    let b = scene();
    let bounds = b.node_bounds()?;
    assert_eq!(bounds[0].unwrap().min, [1., -2., 0.]);
    assert_eq!(bounds[0].unwrap().max, [5., 3., 0.]);
    assert!(bounds[1].is_none());
    let glb = encode(&b)?;
    assert_eq!(glb, encode(&b)?);
    let (doc, raw) = borrowed(&glb)?;
    validate(&doc, raw.bin)?;
    assert_eq!(doc["nodes"][0]["name"], "wing");
    assert_eq!(doc["nodes"][1]["children"], json!([0]));
    assert_eq!(doc["scenes"][0]["nodes"], json!([1, 2]));
    assert_eq!(doc["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(doc["nodes"][0]["mesh"], doc["nodes"][2]["mesh"]);
    assert_eq!(doc["meshes"][0]["name"], "triangle");
    assert_eq!(doc["materials"][0]["name"], "brass");
    assert_eq!(doc["accessors"][0]["min"], json!([-1., -2., 0.]));
    assert_eq!(doc["accessors"][0]["max"], json!([1., 3., 0.]));
    let positions = accessor(&doc, raw.bin, 0)?;
    assert_eq!(positions.count, 3);
    assert_eq!(positions.rows().next().unwrap()[..4], (-1f32).to_le_bytes());
    let typed: gltf_json::Root = serde_json::from_slice(raw.json)?;
    assert_eq!(typed.meshes.len(), 1);
    assert_eq!(typed.accessors.len(), 5);
    Ok(())
}

#[test]
fn optional_streams_can_be_absent_and_invalid_data_fails() -> Result<()> {
    let mut b = scene();
    b.meshes[0].primitives.push(Primitive {
        positions: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        ..Default::default()
    });
    let encoded = encode(&b)?;
    let (doc, _) = borrowed(&encoded)?;
    let p = &doc["meshes"][0]["primitives"][1];
    assert!(p.get("indices").is_none());
    assert_eq!(p["attributes"].as_object().unwrap().len(), 1);
    for mutate in [
        |s: &mut AssetBundle| s.meshes[0].primitives[0].indices[0] = 99,
        |s: &mut AssetBundle| s.meshes[0].primitives[0].material = Some(2),
        |s: &mut AssetBundle| s.meshes[0].primitives[0].positions[0][0] = f32::NAN,
        |s: &mut AssetBundle| s.nodes[0].id = "twin".into(),
        |s: &mut AssetBundle| s.nodes[1].parent = Some(0),
        |s: &mut AssetBundle| s.nodes[0].mesh = Some(1),
        |s: &mut AssetBundle| s.materials[0].metallic = 2.,
    ] {
        let mut bad = b.clone();
        mutate(&mut bad);
        assert!(encode(&bad).is_err());
    }
    Ok(())
}
