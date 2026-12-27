use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_asset::Material;
use ronin_render::{Batch, Camera, Extractor, Frame, Geometry, Instance, Renderer, Vertex};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};

fn asymmetric(w: u32, h: u32) -> Result<Frame> {
    let camera = Camera::look(Vec3::Z * 6., Vec3::ZERO, w as f32 / h as f32, true)?;
    let vertices =
        [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]].map(|position| Vertex {
            position,
            normal: [0., 0., 1.],
            tangent: [1., 0., 0., 1.],
            uv: [0., 0.],
        });
    let geometry = Arc::new(Geometry {
        key: "orientation-panel-v1".into(),
        vertices: vertices.to_vec(),
        indices: vec![0, 1, 2, 0, 2, 3],
    });
    let mut batches = vec![];
    for (id, depth, color) in [
        (1, 0., [0.85, 0.1, 0.01, 1.]),
        (2, -1., [0.01, 0.2, 0.85, 1.]),
    ] {
        let material = Arc::new(Material {
            id: format!("ink-{id}"),
            base_color: color,
            ..Default::default()
        });
        let model = Mat4::from_translation(Vec3::new(3., 2., depth));
        batches.push(Batch {
            geometry: geometry.clone(),
            material,
            instances: vec![Instance { id, model }],
        });
    }
    Ok(Frame {
        tick: 0,
        camera,
        batches,
        ids: [(1, "wall".into()), (2, "hidden_target".into())].into(),
        light_color: Vec3::splat(1.7),
        sun: Vec3::new(0.3, 0.5, 0.8).normalize(),
        shadows: false,
        culled: 0,
        overlay: None,
    })
}

pub fn verify() -> Result<Value> {
    let mut gpu = Renderer::offscreen()?;
    let (w, h) = (257, 193);
    let mut reference = asymmetric(w, h)?;
    ensure!(gpu.draw(&reference, 0, h).is_err(), "invalid resolution");
    gpu.draw(&reference, w, h)?;
    let pending = gpu.capture(&reference)?;
    let frame = pending.finish(&gpu.device)?;
    let [x, y, z] = reference
        .camera
        .project(Vec3::new(3., 2., 0.), w, h)
        .context("E_PROJECTION")?;
    let center = (y.floor() as u32 * w + x.floor() as u32) as usize;
    let color = frame.color.get_pixel(x as u32, y as u32);
    ensure!(
        color[0] > color[2] && frame.ids[center] == 1 && !frame.ids.contains(&2),
        "E_OCCLUSION: wrong surface {color:?}"
    );
    ensure!(
        (frame.depth[center] - z).abs() < 1e-5,
        "E_DEPTH: {} vs {z}",
        frame.depth[center]
    );
    for (index, &id) in frame.ids.iter().enumerate() {
        if id != 0 {
            ensure!(
                index as u32 % w > w / 2 && index as u32 / w < h / 2,
                "E_ORIENTATION: expected upper-right quadrant"
            );
        }
    }
    reference.batches.remove(0);
    gpu.draw(&reference, w, h)?;
    let revealed = gpu.capture(&reference)?.finish(&gpu.device)?;
    ensure!(
        revealed.ids[center] == 2 && revealed.depth[center] > frame.depth[center],
        "E_OCCLUSION: target should be visible"
    );
    let root = Path::new("examples/courtyard");
    let game = ronin_game::Game::open(root, "courtyard", 48291)?;
    let (w, h) = (960, 540);
    let mut extract = Extractor::default();
    let f = extract.extract(&game, Camera::game(&game, "player", w, h)?)?;
    let g = extract.extract(&game, Camera::game(&game, "orthographic", w, h)?)?;
    gpu.draw(&f, w, h)?;
    let capture = gpu.capture(&f)?;
    let before = gpu.metrics();
    gpu.draw(&f, w, h)?;
    let after = gpu.metrics();
    let a = capture.finish(&gpu.device)?;
    let b = gpu.capture(&f)?.finish(&gpu.device)?;
    ensure!(
        a.color == b.color && a.ids == b.ids && a.depth == b.depth,
        "E_RENDER: unstable image after reusing buffers"
    );
    ensure!(
        a.metadata["pixels"].as_object().context("E_IDS")?.len() >= 4,
        "E_RENDER: missing scene objects"
    );
    ensure!(
        after["buffer_reuses"].as_u64().unwrap_or(0) > 0,
        "E_REUSE: no buffers reused"
    );
    a.save(Path::new("target/render/player.png"))?;
    gpu.draw(&g, w, h)?;
    let second = gpu.capture(&g)?.finish(&gpu.device)?;
    second.save(Path::new("target/render/orthographic.png"))?;
    ensure!(
        a.ids != second.ids,
        "E_CAMERA: projections match unexpectedly"
    );
    gpu.recover_offscreen()?;
    gpu.draw(&f, w, h)?;
    let recovered = gpu.capture(&f)?.finish(&gpu.device)?;
    ensure!(
        a.ids == recovered.ids && a.color == recovered.color,
        "E_RECOVERY"
    );
    Ok(
        json!({"ok":true,"recoveries":gpu.metrics()["recoveries"],"backend":after["backend"],"before":before,"after":after,"occlusion":{"wall":frame.metadata["pixels"],"revealed":revealed.metadata["pixels"],"expected_depth":z,"sampled_depth":frame.depth[center]},
       "perspective":a.metadata,"orthographic":second.metadata}),
    )
}
