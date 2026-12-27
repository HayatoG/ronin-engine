use anyhow::Result;
use ronin_forge::{
    SourceAsset,
    activity::Activity,
    bake::{BakeProfile, prepare},
    edit::{Operation, scales},
    model::{Builder, recipe},
};
use std::{fs, path::Path};

#[test]
fn selective_edit_does_not_decode_images_rebuild_simplify_or_recopy() -> Result<()> {
    let bytes = ronin_fixtures::generate()?.remove("hero.glb").unwrap();
    let ptr = bytes.as_ptr();
    let asset = SourceAsset::parse(bytes)?;
    assert_eq!(ptr, asset.bytes().as_ptr());
    let ops = [Operation::scale_local("Helmet", [1.15; 3])];
    let timer = Activity::snapshot();
    for _ in 0..100 {
        assert_eq!(scales(&asset, &ops)?[&3], [1.15; 3]);
    }
    assert_eq!(
        timer.since(),
        Activity {
            inspection_builds: 1,
            ..Default::default()
        }
    );
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("hero.glb");
    fs::write(&file, asset.bytes())?;
    ronin_forge::preview::preview(
        &file,
        &tmp.path().join("preview"),
        &["iso".into()],
        "cpu",
        64,
        0.,
        None,
    )?;
    let r = recipe(Path::new("../../examples/chest/chest.forge.json"))?;
    let b = Builder::default().build(&r)?;
    prepare(b, &BakeProfile::named("game-static")?)?;
    let activity = timer.since();
    assert_eq!(activity.image_decodes, 1);
    assert!(activity.mesh_rebuilds > 0 && activity.simplifications > 0);
    Ok(())
}

#[test]
fn racing_cold_caches_and_one_corrupt_entry_match_a_clean_build() -> Result<()> {
    let r = recipe(Path::new("../../examples/door/door.forge.json"))?;
    let reference = Builder::default().build(&r)?;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path();
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|s| -> Result<()> {
        let tasks = (0..4)
            .map(|_| {
                s.spawn(|| {
                    barrier.wait();
                    Builder::cached(path).build(&r)
                })
            })
            .collect::<Vec<_>>();
        for t in tasks {
            assert_eq!(t.join().unwrap()?, reference);
        }
        Ok(())
    })?;
    let entry = fs::read_dir(path)?.next().unwrap()?.path();
    fs::write(&entry, b"partial")?;
    let mut repaired = Builder::cached(path);
    assert_eq!(repaired.build(&r)?, reference);
    assert_eq!(repaired.misses, 1);
    let mut next = Builder::cached(path);
    assert_eq!(next.build(&r)?, reference);
    assert_eq!(next.misses, 0);
    Ok(())
}
