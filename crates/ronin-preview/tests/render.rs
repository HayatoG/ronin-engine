use anyhow::Result;
use image::{Rgba, RgbaImage};
use ronin_preview::{Triangle, bounds, gpu_vertices, render};
use std::sync::Arc;

fn tri(z: f32, id: u32, color: [f32; 4]) -> Triangle {
    Triangle {
        positions: [[-1., -1., z], [1., -1., z], [0., 1., z]],
        id,
        color,
        ..Default::default()
    }
}

#[test]
fn closest_opaque_id_wins_independent_of_submission_order() -> Result<()> {
    let mut scene = [
        tri(-1., 1, [1., 0., 0., 1.]),
        tri(1., 0x123456, [0., 1., 0., 1.]),
    ];
    let b = bounds(&scene)?;
    let frame = render(&scene, "front", 64, b, None)?;
    let [r, g, b_channel, _] = frame.color.get_pixel(32, 32).0;
    assert!(g > r && g > b_channel);
    assert_eq!(frame.ids.get_pixel(32, 32).0, [0x56, 0x34, 0x12]);
    assert_eq!(frame.normals.get_pixel(32, 32).0, [128, 128, 255]);
    assert!(frame.depth.get_pixel(32, 32)[0] > 230);
    assert_eq!(frame.ids.get_pixel(0, 0).0, [0; 3]);
    assert_eq!(frame.depth.get_pixel(0, 0)[0], 0);
    scene.reverse();
    let other = render(&scene, "front", 64, b, None)?;
    assert_eq!(frame.color, other.color);
    assert_eq!(frame.ids, other.ids);
    assert_eq!(frame.depth, other.depth);
    Ok(())
}

#[test]
fn preview_clips_transparent_texels_and_highlights_only_colour() -> Result<()> {
    let mut scene = [tri(-1., 1, [1., 0., 0., 1.]), tri(1., 2, [1.; 4])];
    let mut texture = RgbaImage::new(2, 1);
    texture.put_pixel(0, 0, Rgba([0, 0, 255, 255]));
    texture.put_pixel(1, 0, Rgba([255, 0, 0, 0]));
    scene[1].texture = Some(Arc::new(texture));
    scene[1].uv = [[0.75, 0.5]; 3];
    let b = bounds(&scene)?;
    let back = render(&scene, "front", 64, b, None)?;
    assert_eq!(back.ids.get_pixel(32, 32)[0], 1);
    scene[1].uv = [[0.25, 0.5]; 3];
    let plain = render(&scene, "front", 64, b, None)?;
    assert_eq!(plain.ids.get_pixel(32, 32)[0], 2);
    assert!(plain.color.get_pixel(32, 32)[2] > 200);
    let selected = render(&scene, "front", 64, b, Some(2))?;
    assert_ne!(plain.color, selected.color);
    assert_eq!(plain.depth, selected.depth);
    assert_eq!(plain.normals, selected.normals);
    assert_eq!(plain.ids, selected.ids);
    Ok(())
}

#[test]
fn fixed_projection_and_masks_match_gpu_coordinates() -> Result<()> {
    let scene = [tri(0., 1, [1.; 4])];
    let b = [[-2., -2., -2.], [2., 2., 2.]];
    for view in ["front", "side", "top", "iso"] {
        let gpu = gpu_vertices(&scene, view, b)?;
        assert_eq!(gpu.len(), 3);
        for v in &gpu {
            assert!(v[0].abs() <= 0.86 && v[1].abs() <= 0.86 && (0.0..=1.0).contains(&v[2]));
            assert_eq!(&v[3..6], &[0., 0., 1.]);
        }
        let image = render(&scene, view, 128, b, None)?;
        assert_eq!(image.color.dimensions(), (128, 128));
        let mut png = std::io::Cursor::new(Vec::new());
        image.color.write_to(&mut png, image::ImageFormat::Png)?;
        assert_eq!(
            image::load_from_memory(png.get_ref())?.to_rgba8(),
            image.color
        );
        if view == "front" || view == "iso" {
            let x0 = gpu
                .iter()
                .map(|v| 64. * (v[0] + 1.))
                .fold(f32::INFINITY, f32::min);
            let first = image
                .ids
                .enumerate_pixels()
                .filter(|(_, _, p)| p[0] == 1)
                .map(|(x, _, _)| x)
                .min()
                .unwrap();
            assert!((first as f32 - x0).abs() <= 1.);
        }
    }
    Ok(())
}

#[test]
fn refuses_nonfinite_input_unknown_cameras_and_oversize_work() {
    let mut t = tri(0., 1, [1.; 4]);
    let b = bounds(std::slice::from_ref(&t)).unwrap();
    assert!(render(std::slice::from_ref(&t), "rear", 64, b, None).is_err());
    assert!(render(std::slice::from_ref(&t), "iso", 4096, b, None).is_err());
    t.positions[0][0] = f32::NAN;
    assert!(bounds(&[t]).is_err());
}
