//! Run from the workspace root in release mode. Inspect and edit the same
//! immutable source 100 times, after three warm-ups, without publication.
use anyhow::Result;
use ronin_forge::{
    SourceAsset,
    edit::{Operation, scales},
};
use std::{hint::black_box, time::Instant};
fn main() -> Result<()> {
    let mut b = ronin_asset_io::decode(&ronin_fixtures::generate()?["hero.glb"])?;
    for i in 0..512 {
        let mut node = b.nodes[4].clone();
        node.id = format!("Copy_{i}");
        node.translation[0] += i as f32;
        b.nodes.push(node);
    }
    let data = ronin_gltf::encode(&b)?;
    let ptr = data.as_ptr();
    let bytes = data.len();
    let src = SourceAsset::parse(data)?;
    let ops = [Operation::scale_local("Copy_511", [1.01; 3])];
    let mut times = vec![];
    for i in 0..103 {
        let t = Instant::now();
        let update = black_box(scales(&src, &ops)?);
        if i >= 3 {
            times.push(t.elapsed().as_nanos());
        }
        assert_eq!(update[&516], [1.01; 3]);
    }
    times.sort_unstable();
    println!(
        "{}",
        serde_json::json!({"input_bytes":bytes,"owned_buffer_reused":ptr==src.bytes().as_ptr(),"warmup":3,"iterations":100,"nodes":b.nodes.len(),"p50_ns":times[49],"p95_ns":times[94]})
    );
    Ok(())
}
