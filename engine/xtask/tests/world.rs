//! Bring the Forge evaluator through an independently computed ECS hierarchy.
use anyhow::Result;
use ronin_world::{Command, Spawn, Transform, World};

#[test]
fn world_matches_forge_at_each_sample() -> Result<()> {
    for name in ["chest", "hero", "door", "narrow"] {
        let asset = ronin_forge_bridge::runtime(name)?;
        let mut world = World::default();
        for (sample, t) in [0., 0.5, 1.].into_iter().enumerate() {
            let nodes = asset.sample(0, t)?;
            for node in nodes.iter().rev() {
                let id = node.id.clone().into();
                let transform = Transform {
                    translation: node.translation,
                    rotation_xyzw: node.rotation,
                    scale: node.scale,
                };
                world.queue(if sample == 0 {
                    Command::Spawn(Spawn {
                        id,
                        transform,
                        parent: node.parent.map(|i| nodes[i].id.clone().into()),
                        components: Default::default(),
                    })
                } else {
                    Command::SetTransform(id, transform)
                });
            }
            world.flush()?;
            let reference = asset.world_matrices(&nodes)?;
            for (node, matrix) in nodes.iter().zip(reference) {
                let actual = world.global(&node.id.clone().into())?.to_cols_array();
                for (i, (a, b)) in actual.into_iter().zip(matrix).enumerate() {
                    assert!(
                        (a - b).abs() <= 1e-5,
                        "{name}/{}/matrix/{i} at {t}s: {a} vs {b}",
                        node.id
                    );
                }
            }
        }
    }
    Ok(())
}
