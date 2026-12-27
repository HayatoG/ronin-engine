//! The viewer accepts published GLB data only. All backends receive the same pose.
use crate::{SourceAsset, storage};
use anyhow::{Context, Result, bail, ensure};
use image::{RgbaImage, imageops};
use ronin_preview::{Triangle, bounds, render};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Arc};

fn triangles(asset: &SourceAsset, time: f32) -> Result<Vec<Triangle>> {
    let doc = asset.json();
    ensure!(
        asset.inspection()?["exact_only"] != true,
        "E_UNSUPPORTED_EXTENSION: opaque model"
    );
    let raw = ronin_gltf::split(asset.bytes())?;
    let bin = raw.bin;
    let clip = doc["animations"]
        .as_array()
        .filter(|a| !a.is_empty())
        .map(|_| 0);
    let pose = ronin_verify::pose(doc, bin, clip, time)?;
    // Only deserialize the JSON. The caller owns the validated BIN and all
    // accessor readers below borrow it directly, including embedded textures.
    let gltf = gltf::Gltf::from_slice(raw.json)?;
    let mut count = 0usize;
    for node in gltf.nodes() {
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                let accessor = primitive
                    .indices()
                    .or_else(|| primitive.get(&gltf::Semantic::Positions))
                    .context("E_MESH: no positions")?;
                count = count
                    .checked_add(accessor.count() / 3)
                    .filter(|&v| v <= 5_000_000)
                    .context("E_LIMIT: preview triangles")?;
            }
        }
    }
    let mut textures = BTreeMap::new();
    let mut tris = Vec::with_capacity(count);
    for node in gltf.nodes() {
        crate::check_cancel()?;
        let Some(mesh) = node.mesh() else { continue };
        let mut offset = 0;
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|b| (b.index() == 0).then_some(bin));
            let n = primitive
                .get(&gltf::Semantic::Positions)
                .context("E_MESH: no positions")?
                .count();
            let vertices = pose.vertices[node.index()]
                .get(offset..offset + n)
                .context("E_MESH: pose range")?;
            offset += n;
            let indices: Vec<u32> = reader
                .read_indices()
                .map(|ii| ii.into_u32().collect())
                .unwrap_or_else(|| (0..n as u32).collect());
            ensure!(
                indices.len().is_multiple_of(3) && tris.len() + indices.len() / 3 <= 5_000_000,
                "E_LIMIT: triangle budget"
            );
            let material = primitive.material().pbr_metallic_roughness();
            let mut set = 0;
            let texture = if let Some(info) = material.base_color_texture() {
                set = info.tex_coord();
                let img = info.texture().source();
                let id = img.index();
                if let std::collections::btree_map::Entry::Vacant(slot) = textures.entry(id) {
                    let gltf::image::Source::View { view, .. } = img.source() else {
                        bail!("E_EXTERNAL_UNSUPPORTED: image")
                    };
                    let data = bin
                        .get(view.offset()..view.offset() + view.length())
                        .context("E_IMAGE: range")?;
                    crate::activity::add(|v| v.image_decodes += 1);
                    slot.insert(Arc::new(image::load_from_memory(data)?.into_rgba8()));
                }
                Some(Arc::clone(&textures[&id]))
            } else {
                None
            };
            let uv: Vec<[f32; 2]> = reader
                .read_tex_coords(set)
                .map(|t| t.into_f32().collect())
                .unwrap_or_default();
            ensure!(
                texture.is_none() || uv.len() == n,
                "E_IMAGE: missing UV set"
            );
            for tri in indices.as_chunks::<3>().0 {
                let idx = tri.map(|i| i as usize);
                ensure!(
                    idx.iter().all(|&i| i < n),
                    "E_MESH: index outside vertex range"
                );
                tris.push(Triangle {
                    positions: idx.map(|i| vertices[i]),
                    id: node.index() as u32 + 1,
                    color: material.base_color_factor(),
                    metallic: material.metallic_factor(),
                    roughness: material.roughness_factor(),
                    uv: idx.map(|i| uv.get(i).copied().unwrap_or_default()),
                    texture: texture.clone(),
                });
            }
        }
    }
    Ok(tris)
}

fn save<P: image::Pixel<Subpixel = u8> + image::PixelWithColorType>(
    img: &image::ImageBuffer<P, Vec<u8>>,
    path: &Path,
) -> Result<()> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)?;
    storage::publish(path, bytes.get_ref(), false)
}

fn gpu(
    tris: &[Triangle],
    view: &str,
    size: u32,
    frame: [[f32; 3]; 2],
) -> Result<(RgbaImage, String)> {
    #[cfg(feature = "gpu")]
    {
        ronin_preview_gpu::render(&ronin_preview::gpu_vertices(tris, view, frame)?, size)
    }
    #[cfg(not(feature = "gpu"))]
    {
        let _ = (tris, view, size, frame);
        bail!("E_NO_RENDER_ADAPTER: rebuild with gpu")
    }
}

pub fn preview(
    input: &Path,
    out: &Path,
    views: &[String],
    backend: &str,
    size: u32,
    time: f32,
    selection: Option<u32>,
) -> Result<Value> {
    ensure!(
        (32..=2048).contains(&size) && views.len() <= 4 && !views.is_empty(),
        "E_LIMIT: dimensions or view count"
    );
    ensure!(
        ["cpu", "wgpu", "auto"].contains(&backend),
        "E_CONTRACT: preview backend"
    );
    ensure!(
        views
            .iter()
            .all(|v| ["front", "side", "top", "iso"].contains(&v.as_str()))
            && views
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == views.len(),
        "E_CONTRACT: duplicate or unknown view"
    );
    let src = SourceAsset::open(input)?;
    let tris = triangles(&src, time)?;
    let frame = bounds(&tris)?;
    let destination = out;
    let stage = storage::StageDir::new(destination)?;
    let out = stage.path();
    let mut sheet = (views.len() == 4).then(|| RgbaImage::new(size * 2, size * 2));
    let mut artifacts = vec![];
    let mut unverified = vec!["normal maps and occlusion".to_owned()];
    let mut device = String::from("cpu");
    for (i, view) in views.iter().enumerate() {
        let mut pixels = ronin_preview::render_checked(
            &tris,
            view,
            size,
            frame,
            selection,
            crate::check_cancel,
        )?;
        if backend != "cpu" {
            match gpu(&tris, view, size, frame) {
                Ok((color, adapter)) => {
                    pixels.color = color;
                    device = adapter;
                    if i == 0 {
                        unverified.push(
                            "GPU textures and highlighting, auxiliary maps rendered on CPU".into(),
                        );
                    }
                }
                Err(e) if backend == "auto" && e.to_string().contains("E_NO_RENDER_ADAPTER") => {
                    unverified.push(e.to_string());
                }
                Err(e) => return Err(e),
            }
        }
        let name = out.join(format!("{view}.png"));
        save(&pixels.color, &name)?;
        save(&pixels.depth, &out.join(format!("{view}-depth.png")))?;
        save(&pixels.ids, &out.join(format!("{view}-ids.png")))?;
        save(&pixels.normals, &out.join(format!("{view}-normals.png")))?;
        if let Some(sheet) = &mut sheet {
            imageops::replace(
                sheet,
                &pixels.color,
                (i % 2) as i64 * size as i64,
                (i / 2) as i64 * size as i64,
            );
        }
        artifacts.push(destination.join(format!("{view}.png")));
    }
    if let Some(sheet) = sheet {
        let name = out.join("sheet.png");
        save(&sheet, &name)?;
        artifacts.push(destination.join("sheet.png"));
    }
    let ids: Vec<_> = src.inspection()?["nodes"]
        .as_array()
        .context("E_MESH: nodes")?
        .iter()
        .enumerate()
        .map(|(i, n)| json!({"rgb_id":i+1,"node":n["id"],"name":n["name"]}))
        .collect();
    storage::publish(
        &out.join("objects.json"),
        &serde_json::to_vec_pretty(&ids)?,
        false,
    )?;
    stage.commit()?;
    Ok(
        json!({"backend":device,"source_hash":src.hash(),"artifacts":artifacts,"bounds":frame,
        "unverified":unverified,"metrics":{"size":size,"triangles":tris.len(),"time":time}}),
    )
}

pub fn compare_poses(before: &Path, after: &Path, output: &Path) -> Result<()> {
    let mut scenes = vec![];
    let mut frame = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
    for path in [before, after] {
        let source = SourceAsset::open(path)?;
        for time in [0., 0.5, 1.] {
            let tris = triangles(&source, time)?;
            let b = bounds(&tris)?;
            for k in 0..3 {
                frame[0][k] = frame[0][k].min(b[0][k]);
                frame[1][k] = frame[1][k].max(b[1][k]);
            }
            scenes.push(tris);
        }
    }
    let mut sheet = RgbaImage::new(3 * 512, 2 * 512);
    for (i, tris) in scenes.iter().enumerate() {
        let f = render(tris, "iso", 512, frame, None)?;
        imageops::replace(
            &mut sheet,
            &f.color,
            (i % 3) as i64 * 512,
            (i / 3) as i64 * 512,
        );
    }
    let inspected = SourceAsset::open(before)?.inspect()?;
    if let Some(index) = inspected["nodes"].as_array().and_then(|nodes| {
        nodes
            .iter()
            .position(|n| n["name"] == "Helmet" && n["eligible"] == true)
    }) {
        let only: Vec<_> = scenes
            .iter()
            .map(|ts| {
                ts.iter()
                    .filter(|t| t.id == index as u32 + 1)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .collect();
        let all: Vec<_> = only.iter().flatten().cloned().collect();
        let limits = bounds(&all)?;
        let mut detail = RgbaImage::new(3 * 256, 2 * 256);
        for (i, tris) in only.iter().enumerate() {
            let f = render(tris, "iso", 256, limits, None)?;
            imageops::replace(
                &mut detail,
                &f.color,
                (i % 3) as i64 * 256,
                (i / 3) as i64 * 256,
            );
        }
        save(&detail, &output.with_file_name("helmet-detail.png"))?;
    }
    save(&sheet, output)
}
