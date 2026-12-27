//! CPU interpretation of the contract, in right-handed metres with +Y up.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_asset::{AssetBundle, Bounds, collision::Shape};
use serde_json::{Value, json};
use std::io::Cursor;

pub(super) fn textures(bundle: &AssetBundle) -> Result<Value> {
    let mut out = json!({});
    for m in &bundle.materials {
        let s = &m.surface;
        for (name, slot) in [
            ("base", &s.base_color_texture),
            ("normal", &s.normal_texture),
            ("occlusion", &s.occlusion_texture),
            ("metallic_roughness", &s.metallic_roughness_texture),
            ("emissive", &s.emissive_texture),
        ] {
            let Some(slot) = slot else { continue };
            let mut reader =
                image::ImageReader::new(Cursor::new(&*slot.image.bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(512 << 20);
            reader.limits(limits);
            let image = reader.decode()?.into_rgba8();
            let (w, h) = image.dimensions();
            ensure!(w > 0 && h > 0, "E_TEXTURE: dimensions");
            let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)]
                .map(|(x, y)| image.get_pixel(x, y).0);
            out[&m.id][name] = json!({"width":w,"height":h,"uv_set":slot.tex_coord,
                "corners_rgba":corners,"sampler":slot.sampler});
        }
    }
    Ok(out)
}

fn bounds(points: impl IntoIterator<Item = Vec3>) -> Result<Bounds> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = -min;
    for point in points {
        ensure!(point.is_finite(), "E_BOUNDS: non-finite point");
        min = min.min(point);
        max = max.max(point);
    }
    ensure!(min.is_finite(), "E_BOUNDS: no points");
    Ok(Bounds {
        min: min.to_array(),
        max: max.to_array(),
    })
}

fn collider(shape: &Shape, matrix: Mat4) -> Result<Bounds> {
    let transform = |p| matrix.transform_point3(Vec3::from_array(p));
    let (center, half) = match shape {
        Shape::Convex { points } => return bounds(points.iter().copied().map(transform)),
        Shape::Box {
            center,
            half_extents,
        } => (
            transform(*center),
            matrix.x_axis.truncate().abs() * half_extents[0]
                + matrix.y_axis.truncate().abs() * half_extents[1]
                + matrix.z_axis.truncate().abs() * half_extents[2],
        ),
        Shape::Sphere { center, radius } | Shape::Capsule { center, radius, .. } => {
            let segment = match shape {
                Shape::Capsule { half_height, .. } => *half_height,
                _ => 0.,
            };
            let half = Vec3::from_array(std::array::from_fn(|i| {
                let row = matrix.row(i).truncate();
                row.length() * radius + row.y.abs() * segment
            }));
            (transform(*center), half)
        }
    };
    bounds([center - half, center + half])
}

fn pose(b: &AssetBundle, clip: usize, time: f32) -> Result<Value> {
    let nodes = b.sample(clip, time)?;
    let world = b.world_matrices(&nodes)?;
    let mut matrices = json!({});
    let mut positions = json!({});
    let mut extents = json!({});
    let mut colliders = json!({});
    let mut orientation = json!({});
    for (i, n) in nodes.iter().enumerate() {
        let id = &n.id;
        let m = Mat4::from_cols_array(&world[i]);
        matrices[id] = json!(world[i]);
        let Some(index) = n.mesh else {
            continue;
        };
        let mut all = vec![];
        let mut fronts = vec![];
        for (part, p) in b.meshes[index].primitives.iter().enumerate() {
            let points = b.deformed_positions(&nodes, i, part)?;
            let [a, b, c] = [0, 1, 2]
                .map(|k| Vec3::from_array(points[p.indices.get(k).map_or(k, |&i| i as usize)]));
            let front = (b - a)
                .cross(c - a)
                .try_normalize()
                .context("E_ORIENTATION: degenerate triangle")?;
            fronts.push(front.to_array());
            all.push(points);
        }
        extents[id] = json!(bounds(all.iter().flatten().copied().map(Vec3::from_array))?);
        orientation[id] = json!({"flipped":m.determinant()<0.,"front_normals":fronts});
        positions[id] = json!(all);
    }
    for c in &b.colliders {
        let id = &nodes[c.node].id;
        colliders[id] = json!(collider(&c.shape, Mat4::from_cols_array(&world[c.node]))?);
    }
    ensure!(
        colliders
            .as_object()
            .is_some_and(|o| o.len() == nodes.iter().filter(|n| n.mesh.is_some()).count()),
        "E_COLLIDER: incomplete sample coverage"
    );
    Ok(
        json!({"time":time,"matrices":matrices,"positions":positions,"bounds":extents,
        "colliders":colliders,"orientation":orientation}),
    )
}

pub(super) fn poses(b: &AssetBundle) -> Result<Value> {
    let mut poses = json!({});
    for (i, clip) in b.clips.iter().enumerate() {
        let mut samples = vec![];
        for fraction in [0., 0.25, 0.50, 0.75, 1.] {
            samples.push(pose(b, i, clip.duration() * fraction)?);
        }
        poses[&clip.id] = json!(samples);
    }
    Ok(poses)
}
