use anyhow::Result;
use ronin_forge::{model, preview};
use std::{fs, path::Path};

#[test]
fn t10_four_cpu_views_have_occlusion_and_object_ids() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let glb = dir.path().join("chest.glb");
    let out = dir.path().join("views");
    model::build(Path::new("../../examples/chest/chest.forge.json"), &glb)?;
    let views = ["front", "side", "top", "iso"].map(String::from);
    preview::preview(&glb, &out, &views, "cpu", 192, 0., None)?;
    assert_eq!(image::image_dimensions(out.join("sheet.png"))?, (384, 384));
    for view in &views {
        let ids = image::open(out.join(format!("{view}-ids.png")))?.to_rgb8();
        assert_eq!(ids.dimensions(), (192, 192));
        let visible = ids
            .pixels()
            .map(|v| v.0)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(visible.len() > 2 && visible.contains(&[0, 0, 0]));
        let depth = image::open(out.join(format!("{view}-depth.png")))?.to_luma8();
        assert!(depth.as_raw().iter().filter(|v| **v != 0).count() > 500);
        let color = image::open(out.join(format!("{view}.png")))?.to_rgba8();
        assert!(
            color
                .pixels()
                .map(|v| v.0)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                > 12
        );
    }
    let bytes = fs::read(out.join("iso.png"))?;
    assert!(preview::preview(&glb, &out, &views, "cpu", 192, 0., Some(1)).is_err());
    assert_eq!(fs::read(out.join("iso.png"))?, bytes);
    Ok(())
}

#[test]
fn compare_three_poses_with_a_fixed_camera() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = |name| dir.path().join(name);
    let before = ronin_fixtures::generate()?.remove("hero.glb").unwrap();
    let after = ronin_gltf::rewrite_scales(&before, &[(3, [1.15; 3])].into())?;
    fs::write(path("before.glb"), before)?;
    fs::write(path("after.glb"), after)?;
    preview::compare_poses(
        &path("before.glb"),
        &path("after.glb"),
        &path("comparison.png"),
    )?;
    let img = image::open(path("comparison.png"))?.to_rgb8();
    assert_eq!(img.dimensions(), (1536, 1024));
    for x in [0, 512, 1024] {
        let mut changed = 0;
        for i in x..x + 512 {
            for j in 0..512 {
                if img.get_pixel(i, j) != img.get_pixel(i, j + 512) {
                    changed += 1;
                }
            }
        }
        assert!((20..12000).contains(&changed), "{changed} changed pixels");
    }
    Ok(())
}
