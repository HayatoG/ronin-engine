use anyhow::Result;
use ronin_forge_bridge::{native, pair, runtime};
#[test]
fn same_hinges_and_motion() -> Result<()> {
    for (name, hinge, pivot) in [
        ("chest", "lid", [0., 0.52, -0.34]),
        ("door", "gate", [-0.45, 0., 0.]),
        ("narrow", "gate", [-0.325, 0., 0.]),
    ] {
        let a = native(name)?;
        let b = runtime(name)?;
        assert_eq!(a.revision, b.revision);
        assert_eq!(a.clips, b.clips);
        assert_eq!(a.clips[0].id, "open");
        assert_eq!(a.node_bounds()?, b.node_bounds()?);
        assert_eq!(a.nodes, b.nodes);
        assert_eq!(a.colliders, b.colliders);
        let i = a.nodes.iter().position(|n| n.id == hinge).unwrap();
        let rest = a.world_matrices(&a.nodes)?;
        for t in [0., 0.5, 1.] {
            let left = a.world_matrices(&a.sample(0, t)?)?;
            let right = b.world_matrices(&b.sample(0, t)?)?;
            assert_eq!(left, right);
            assert_eq!(&left[i][12..15], &pivot);
            if t > 0. {
                assert_ne!(left[i], rest[i]);
            }
        }
    }
    Ok(())
}
#[test]
fn swapped_manifest_is_rejected() -> Result<()> {
    assert!(ronin_asset_io::load(&pair("door")?.0, &pair("chest")?.1).is_err());
    Ok(())
}
