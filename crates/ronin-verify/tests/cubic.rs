//! T12. Numeric oracles use the known solid rotations and spline midpoints,
//! independently of the pose evaluator, glam and the production GLB writer.
use anyhow::Result;
use ronin_verify::{pose, sample_times};
use serde_json::{Value, json};

#[derive(Default)]
struct Data {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Data {
    fn push(&mut self, data: Vec<u8>, mut meta: Value) -> usize {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        meta["bufferView"] = json!(self.views.len());
        self.views
            .push(json!({"buffer":0,"byteLength":data.len(),"byteOffset":self.bytes.len()}));
        self.bytes.extend(data);
        self.accessors.push(meta);
        self.accessors.len() - 1
    }
    fn floats<const N: usize>(&mut self, values: &[[f32; N]]) -> usize {
        let kind = match N {
            1 => "SCALAR",
            3 => "VEC3",
            4 => "VEC4",
            _ => unreachable!(),
        };
        self.push(
            values
                .iter()
                .flatten()
                .flat_map(|x| x.to_le_bytes())
                .collect(),
            json!({"type":kind,"componentType":5126,"count":values.len()}),
        )
    }
    fn quad(&mut self, row: [u8; 4], short: bool, weights: bool) -> usize {
        let data = row.repeat(3);
        let values = if short {
            data.into_iter()
                .flat_map(|n| (u16::from(n) * if weights { 257 } else { 1 }).to_le_bytes())
                .collect()
        } else {
            data
        };
        self.push(values,json!({"type":"VEC4","componentType":if short {5123}else{5121},"normalized":weights,"count":3}))
    }
}

fn fixture(short: bool) -> (Value, Vec<u8>) {
    let mut data = Data::default();
    let p = data.floats(&[[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    let a = data.floats(&[[0., 1., 0.]; 3]);
    let b = data.floats(&[[0., 0., 1.]; 3]);
    for (i, min, max) in [
        (p, [0, 0, 0], [1, 1, 1]),
        (a, [0, 1, 0], [0, 1, 0]),
        (b, [0, 0, 1], [0, 0, 1]),
    ] {
        data.accessors[i]["min"] = json!(min);
        data.accessors[i]["max"] = json!(max);
    }
    let joints = data.quad([0, 1, 2, 3], short, false);
    let weights = data.quad([51; 4], short, true);
    let tail = data.quad([4, 0, 0, 0], short, false);
    let last = data.quad([51, 0, 0, 0], short, true);
    let time = data.floats(&[[1.], [3.], [3.5]]);
    data.accessors[time]["min"] = json!([1.]);
    data.accessors[time]["max"] = json!([3.5]);
    let zero = [0.; 4];
    let rotation = data.floats(&[
        zero,
        [0., 0., 0., 1.],
        zero,
        zero,
        [0., 1., 0., 0.],
        zero,
        zero,
        [0., 0., 0., -1.],
        zero,
    ]);
    let smile = data.floats(&[
        [0.],
        [0.],
        [0.],
        [0.2],
        [1.],
        [-0.2],
        [-0.5],
        [0.4],
        [1.],
        [0.8],
        [0.],
        [1.],
        [0.5],
        [-1.],
        [0.5],
        [0.5],
        [0.],
        [0.],
    ]);
    let primitive = json!({"attributes":{"POSITION":p,"JOINTS_0":joints,"WEIGHTS_0":weights,"JOINTS_1":tail,"WEIGHTS_1":last},
        "targets":[{"POSITION":a},{"POSITION":b}]});
    let mut nodes: Vec<_> = (0..5).map(|x| json!({"translation":[x,0,0]})).collect();
    nodes.push(json!({"children":[0,1,2,3,4]}));
    nodes.push(json!({"mesh":0,"skin":0}));
    let doc = json!({
        "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[5,6]}],
        "nodes":nodes,"skins":[{"skeleton":5,"joints":[0,1,2,3,4]}],
        "meshes":[{"primitives":[primitive,primitive],"weights":[0.,0.]}],
        "animations":[{"samplers":[
            {"input":time,"output":rotation,"interpolation":"CUBICSPLINE"},
            {"input":time,"output":smile,"interpolation":"CUBICSPLINE"}
        ],"channels":[
            {"sampler":0,"target":{"node":5,"path":"rotation"}},
            {"sampler":1,"target":{"node":6,"path":"weights"}}
        ]}],
        "buffers":[{"byteLength":data.bytes.len()}],"bufferViews":data.views,"accessors":data.accessors
    });
    (doc, data.bytes)
}

fn close(actual: [f32; 3], expected: [f32; 3]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() <= 1e-5, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn t12_cubic_morph_before_skin_and_five_quantized_influences() -> Result<()> {
    for short in [false, true] {
        let (doc, bin) = fixture(short);
        assert_eq!(sample_times(&doc, &bin, 0)?, [1., 2., 3., 3.25, 3.5]);
        // The five joints add mean([0,1,2,3,4]) = 2 to the X coordinate.
        // At each midpoint the two morph weights equal the mean of their
        // values plus one eighth of the tangent difference times duration.
        // Rotation progresses through exact quarter turns at the five samples.
        for (t, expected) in [
            (-2., [3., 0., 0.2]),
            (1., [3., 0., 0.2]),
            (2., [0.35, 0.875, -3.]),
            (3., [-3., 1., -0.8]),
            (3.25, [-0.775, 0.71875, 3.]),
            (3.5, [3., 0.5, 0.5]),
            (8., [3., 0.5, 0.5]),
        ] {
            let result = pose(&doc, &bin, Some(0), t)?;
            assert_eq!(result.vertices[6].len(), 6);
            close(result.vertices[6][0], expected);
            close(result.vertices[6][3], expected);
        }
    }
    Ok(())
}

#[test]
fn step_switches_at_the_exact_key_and_clamps() -> Result<()> {
    let (mut doc, bin) = ronin_gltf::parse(&ronin_fixtures::generate()?["hero.glb"])?;
    for sampler in doc["animations"][0]["samplers"].as_array_mut().unwrap() {
        sampler["interpolation"] = json!("STEP");
    }
    for time in [-1., 0., 0.5, 0.99999] {
        close(
            pose(&doc, &bin, Some(0), time)?.vertices[3][0],
            [0.1, 1.7, 0.],
        );
    }
    for time in [1., 1.1] {
        close(
            pose(&doc, &bin, Some(0), time)?.vertices[3][0],
            [0., 1.7, -0.1],
        );
    }
    Ok(())
}

#[test]
fn rejects_singular_samples_bad_times_and_corrupted_second_sets() {
    let (doc, bin) = fixture(false);
    let offset = |accessor: usize| {
        let view = doc["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
        doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize
    };
    for (slot, value) in [(5, 0), (5, 5), (6, 50)] {
        let mut bad = bin.clone();
        bad[offset(slot)] = value;
        assert!(pose(&doc, &bad, Some(0), 2.).is_err());
    }
    let mut bad = bin.clone();
    let at = offset(7) + 4;
    bad[at..at + 4].copy_from_slice(&1f32.to_le_bytes());
    assert!(sample_times(&doc, &bad, 0).is_err());
    let mut bad = bin.clone();
    let at = offset(8) + 4 * 16;
    bad[at..at + 16].fill(0);
    assert!(pose(&doc, &bad, Some(0), 1.).is_err());
    bad[at + 12..at + 16].copy_from_slice(&(-1f32).to_le_bytes());
    assert!(pose(&doc, &bad, Some(0), 2.).is_err());
    let mut bad = doc.clone();
    bad["accessors"][9]["count"] = json!(17);
    assert!(pose(&bad, &bin, Some(0), 2.).is_err());
    let mut bad = doc.clone();
    bad["nodes"][6]["weights"] = json!([1.]);
    assert!(pose(&bad, &bin, Some(0), 2.).is_err());
}
