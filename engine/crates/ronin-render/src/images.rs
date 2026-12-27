//! Explicit screenshot comparison and contact sheets. No readback or file I/O
//! occurs during ordinary presentation.
use crate::Capture;
use anyhow::{Context, Result, ensure};
use image::{
    ColorType, ImageDecoder, ImageFormat, Limits, Rgba, RgbaImage, codecs::png::PngDecoder,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufWriter, Cursor, Read, Write},
    path::Path,
};

const MAX_PIXELS: u64 = 4096 * 4096;

#[derive(Deserialize, PartialEq)]
struct View {
    eye: [f32; 3],
    target: [f32; 3],
    orthographic: bool,
    view_projection_columns: [f32; 16],
    near_m: f32,
    far_m: f32,
}

#[derive(Deserialize)]
struct Info<'a> {
    width: u32,
    height: u32,
    tick: u64,
    camera: View,
    #[serde(borrow)]
    entities: BTreeMap<u32, &'a str>,
}

fn info(m: &Value) -> Result<Info<'_>> {
    ensure!(
        m["schema_version"] == 1
            && m["origin"] == "top_left"
            && m["renderer"]["backend"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 64)
            && m["depth_encoding"] == "device_z_0_to_1_f32le"
            && m["id_encoding"] == "rgb_le_u24_zero_is_background",
        "E_CAPTURE: unsupported version or encoding"
    );
    let info = Info::deserialize(m).context("E_CAPTURE: invalid metadata")?;
    let (w, h) = (info.width, info.height);
    ensure!(
        (1..=8192).contains(&w)
            && (1..=8192).contains(&h)
            && u64::from(w) * u64::from(h) <= MAX_PIXELS,
        "E_LIMIT: capture dimensions"
    );
    let v = &info.camera;
    let vp = glam::Mat4::from_cols_array(&v.view_projection_columns);
    ensure!(
        v.eye.iter().chain(&v.target).all(|x| x.is_finite())
            && v.eye != v.target
            && vp.is_finite()
            && vp.determinant() != 0.
            && vp.inverse().is_finite()
            && v.far_m.is_finite()
            && v.near_m > 0.
            && v.far_m > v.near_m,
        "E_CAPTURE: invalid camera"
    );
    let mut names = std::collections::BTreeSet::new();
    for (&id, &name) in &info.entities {
        ensure!(
            (1..=0xffffff).contains(&id)
                && !name.is_empty()
                && name.len() <= 256
                && names.insert(name),
            "E_CAPTURE: invalid entity binding"
        );
    }
    Ok(info)
}

fn checked(capture: &Capture) -> Result<Info<'_>> {
    let info = info(&capture.metadata)?;
    let len = (info.width * info.height) as usize;
    ensure!(
        capture.color.dimensions() == (info.width, info.height)
            && capture.ids.len() == len
            && capture.depth.len() == len,
        "E_CAPTURE: buffer size differs from metadata"
    );
    Ok(info)
}

fn bytes(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).context("E_CAPTURE: missing file")?;
    ensure!(meta.is_file(), "E_PATH: expected regular capture file");
    ensure!(meta.len() <= limit, "E_LIMIT: capture file");
    let mut data = Vec::with_capacity(meta.len() as usize);
    File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 == meta.len(),
        "E_CAPTURE: file size changed"
    );
    Ok(data)
}

fn png(path: &Path, info: &Info<'_>, kind: ColorType) -> Result<Vec<u8>> {
    let raw = u64::from(info.width) * u64::from(info.height) * u64::from(kind.bytes_per_pixel());
    let data = bytes(path, raw + raw / 4 + (1 << 20))?;
    ensure!(
        data.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82"),
        "E_CAPTURE: incomplete PNG"
    );
    let mut limits = Limits::default();
    limits.max_image_width = Some(info.width);
    limits.max_image_height = Some(info.height);
    limits.max_alloc = Some(raw + (8 << 20));
    let png =
        PngDecoder::with_limits(Cursor::new(data), limits).context("E_CAPTURE: invalid PNG")?;
    ensure!(
        !png.is_apng()?
            && png.dimensions() == (info.width, info.height)
            && png.color_type() == kind,
        "E_CAPTURE: unexpected image format"
    );
    let mut pixels = vec![0u8; raw as usize];
    png.read_image(&mut pixels)
        .context("E_CAPTURE: invalid pixels")?;
    Ok(pixels)
}

fn check_hash(m: &Value, plane: &str, raw: &[u8]) -> Result<()> {
    ensure!(
        m["buffers_blake3"][plane].as_str() == Some(blake3::hash(raw).to_hex().as_str()),
        "E_CAPTURE_INTEGRITY: {plane} hash differs"
    );
    Ok(())
}

/// Read all five files written by Capture::save. Hash the decoded GPU planes
/// (ID alpha is zero there). Also verify the derived 16-bit depth preview.
pub fn read(path: &Path) -> Result<Capture> {
    ensure!(
        path.extension().is_some_and(|e| e == "png"),
        "E_USAGE: capture must be .png"
    );
    let metadata: Value = serde_json::from_slice(&bytes(&path.with_extension("json"), 4 << 20)?)
        .context("E_CAPTURE: invalid JSON")?;
    let info = info(&metadata)?;
    let color = png(path, &info, ColorType::Rgba8)?;
    check_hash(&metadata, "color", &color)?;
    let color =
        RgbaImage::from_raw(info.width, info.height, color).context("E_CAPTURE: color size")?;
    let ids = {
        let mut raw = png(&path.with_extension("ids.png"), &info, ColorType::Rgba8)?;
        for pixel in raw.as_chunks_mut::<4>().0 {
            ensure!(pixel[3] == 255, "E_CAPTURE_INTEGRITY: invalid ID alpha");
            pixel[3] = 0;
        }
        check_hash(&metadata, "ids", &raw)?;
        let mut counts = BTreeMap::<u32, u64>::new();
        let mut ids = Vec::with_capacity(raw.len() / 4);
        for px in raw.as_chunks::<4>().0 {
            let id = u32::from_le_bytes(*px);
            ensure!(
                id == 0 || info.entities.contains_key(&id),
                "E_CAPTURE_INTEGRITY: unbound ID"
            );
            *counts.entry(id).or_default() += 1;
            ids.push(id);
        }
        ensure!(
            metadata["pixels"] == serde_json::to_value(counts)?,
            "E_CAPTURE_INTEGRITY: ID histogram differs"
        );
        ids
    };
    let depth = {
        let size = u64::from(info.width) * u64::from(info.height) * 4;
        let raw = bytes(&path.with_extension("depth.f32"), size)?;
        ensure!(raw.len() as u64 == size, "E_CAPTURE: depth size");
        check_hash(&metadata, "depth", &raw)?;
        let preview = png(&path.with_extension("depth.png"), &info, ColorType::L16)?;
        let mut depth = Vec::with_capacity(raw.len() / 4);
        for (bytes, lum) in raw
            .as_chunks::<4>()
            .0
            .iter()
            .zip(preview.as_chunks::<2>().0)
        {
            let z = f32::from_le_bytes(*bytes);
            ensure!(
                (0.0..=1.0).contains(&z) && u16::from_ne_bytes(*lum) == (z * 65535.).round() as u16,
                "E_CAPTURE_INTEGRITY: invalid depth or preview"
            );
            depth.push(z);
        }
        depth
    };
    Ok(Capture {
        color,
        ids,
        depth,
        metadata,
    })
}

/// Fixed framing uses the f32 camera values sent to the renderer. Resolve the
/// entity name separately per frame. The union includes every newly exposed or
/// lost pixel, even when the object's colour matches its occluder exactly.
pub fn compare(a: &Capture, b: &Capture, object: Option<&str>) -> Result<Value> {
    let (l, r) = (checked(a)?, checked(b)?);
    ensure!(
        l.width == r.width && l.height == r.height && l.camera == r.camera,
        "E_CAPTURE_FRAMING: resolution or camera differs"
    );
    let resolve = |info: &Info<'_>| {
        info.entities
            .iter()
            .find_map(|(&id, &name)| (Some(name) == object).then_some(id))
    };
    let (id_l, id_r) = (resolve(&l), resolve(&r));
    ensure!(
        object.is_none() || id_l.is_some() || id_r.is_some(),
        "E_REFERENCE: no such object in either capture"
    );
    let left_backend = &a.metadata["renderer"]["backend"];
    let right_backend = &b.metadata["renderer"]["backend"];
    // repeat_capture_noise on Apple M4, 3 cameras x 4 repeats including device
    // recovery: peak RGBA error 0, mask XOR 0. Allow one 8-bit rounding step.
    // Do not extend that allowance to unmeasured backends or mixed pairs.
    let (profile, threshold) = if left_backend == "Metal" && right_backend == "Metal" {
        ("metal", 1u8)
    } else {
        ("strict_unmeasured", 0u8)
    };
    let (mut left, mut right, mut union, mut xor, mut changed) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut total, mut squared, mut peak) = (0u64, 0u64, 0u8);
    for (i, (p, q)) in a.color.pixels().zip(b.color.pixels()).enumerate() {
        let on_left = object.is_none() || id_l == Some(a.ids[i]);
        let on_right = object.is_none() || id_r == Some(b.ids[i]);
        if !(on_left || on_right) {
            continue;
        }
        left += u64::from(on_left);
        right += u64::from(on_right);
        union += 1;
        xor += u64::from(on_left != on_right);
        let mut delta = 0;
        for (x, y) in p.0.into_iter().zip(q.0) {
            let d = x.abs_diff(y);
            delta = delta.max(d);
            total += u64::from(d);
            squared += u64::from(d).pow(2);
        }
        peak = peak.max(delta);
        changed += u64::from(delta > threshold || on_left != on_right);
    }
    let ratio = |n: u64| (union > 0).then(|| n as f64 / union as f64);
    Ok(json!({
        "changed":changed>0,"comparable":union>0,"object":object,"width":l.width,"height":l.height,
        "left_tick":l.tick,"right_tick":r.tick,"left_backend":left_backend,"right_backend":right_backend,
        "left_pixels":left,"right_pixels":right,"compared_pixels":union,"changed_pixels":changed,
        "changed_fraction":ratio(changed),"mask_changed_pixels":xor,"mask_iou":ratio(union-xor),
        "mean_abs_error":ratio(total).map(|x|x/4.),"rmse":ratio(squared).map(|x|(x/4.).sqrt()),
        "max_channel_delta":peak,"tolerance":{"profile":profile,"channel_delta":threshold,
            "allowed_pixels":0,"mask_exact":true,"units":"rgba8"}
    }))
}

// Hand-drawn 5x7 capitals and tabular digits keep titles independent of host
// fonts, locales and display servers.
fn glyph(ch: u8) -> [u8; 7] {
    match ch {
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'I' => [14, 4, 4, 4, 4, 4, 14],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 2, 4, 8, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 16, 30, 1, 1, 30],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        _ => [0; 7],
    }
}

fn caption(canvas: &mut RgbaImage, x: u32, y: u32, tick: u64) {
    for (i, c) in format!("TICK {tick}").bytes().enumerate() {
        let tint = if i < 4 {
            Rgba([238, 151, 87, 255])
        } else {
            Rgba([248, 242, 223, 255])
        };
        for (row, bits) in glyph(c).into_iter().enumerate() {
            for col in 0..5 {
                if bits & (16 >> col) != 0 {
                    for dy in 0..2 {
                        for dx in 0..2 {
                            canvas.put_pixel(
                                x + i as u32 * 12 + col * 2 + dx,
                                y + row as u32 * 2 + dy,
                                tint,
                            );
                        }
                    }
                }
            }
        }
    }
}

fn publish(image: &RgbaImage, out: &Path) -> Result<()> {
    let parent = out.parent().context("E_PATH: output directory")?;
    fs::create_dir_all(parent)?;
    if let Ok(stat) = fs::symlink_metadata(out) {
        ensure!(stat.is_file(), "E_PATH: expected regular sheet output");
    }
    let path = parent.join(format!(
        ".ronin-sheet-{}-{:?}.tmp",
        std::process::id(),
        std::thread::current().id()
    ));
    let file = File::create_new(&path)?;
    let result = (|| -> Result<()> {
        let mut writer = BufWriter::new(file);
        image.write_to(&mut writer, ImageFormat::Png)?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        fs::rename(&path, out)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result
}

/// Arrange frames in caller order with full, uncropped images and a separate
/// title bar for each simulation tick. The sheet has no depth or ID sidecars.
pub fn sheet(captures: &[Capture], columns: u32, out: &Path) -> Result<Value> {
    ensure!(
        out.to_str().is_some() && out.extension().is_some_and(|ext| ext == "png"),
        "E_USAGE: expected output .png"
    );
    ensure!(
        (1..=64).contains(&captures.len()) && (1..=16).contains(&columns),
        "E_LIMIT: expected 1..64 frames and 1..16 columns"
    );
    let count = captures.len() as u32;
    let columns = columns.min(count);
    let rows = count.div_ceil(columns);
    let mut ticks = Vec::with_capacity(captures.len());
    let (mut w, mut h) = (320u32, 96u32);
    let mut cells = Vec::with_capacity(captures.len());
    for capture in captures {
        let meta = checked(capture)?;
        ticks.push(meta.tick);
        let scale = (480. / f64::from(meta.width))
            .min(300. / f64::from(meta.height))
            .min(1.);
        let cw = (f64::from(meta.width) * scale).round().max(1.) as u32;
        let ch = (f64::from(meta.height) * scale).round().max(1.) as u32;
        w = w.max(cw);
        h = h.max(ch);
        cells.push((cw, ch));
    }
    const GAP: u32 = 12;
    const BAR: u32 = 34;
    let width = columns * (w + GAP) + GAP;
    let height = rows * (h + BAR + GAP) + GAP;
    let mut sheet = RgbaImage::from_pixel(width, height, Rgba([13, 18, 25, 255]));
    let title = RgbaImage::from_pixel(w, BAR, Rgba([32, 41, 53, 255]));
    for (i, (capture, (cw, ch))) in captures.iter().zip(cells).enumerate() {
        let x = GAP + (i as u32 % columns) * (w + GAP);
        let y = GAP + (i as u32 / columns) * (h + BAR + GAP);
        image::imageops::replace(&mut sheet, &title, x.into(), y.into());
        caption(&mut sheet, x + 10, y + 10, ticks[i]);
        let tile = image::imageops::thumbnail(&capture.color, cw, ch);
        image::imageops::replace(
            &mut sheet,
            &tile,
            (x + (w - cw) / 2).into(),
            (y + BAR + (h - ch) / 2).into(),
        );
    }
    publish(&sheet, out)?;
    Ok(
        json!({"ok":true,"artifacts":[out],"frames":count,"ticks":ticks,
        "columns":columns,"rows":rows,"width":width,"height":height}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "measures repeat capture error on the installed graphics adapter"]
    fn repeat_capture_noise() -> Result<()> {
        use crate::{Camera, Extractor, Renderer};
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/courtyard");
        let game = ronin_game::Game::open(&root, "courtyard", 48291)?;
        let mut renderer = Renderer::offscreen()?;
        let mut extractor = Extractor::default();
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("reference.png");
        let (w, h) = (641, 359);
        for name in ["player", "overview", "orthographic"] {
            let camera = Camera::game(&game, name, w, h)?;
            let frame = extractor.extract(&game, camera)?;
            renderer.draw(&frame, w, h)?;
            let reference = renderer.capture(&frame)?.finish(&renderer.device)?;
            reference.save(&path)?;
            let a = read(&path)?;
            let mut peak = 0;
            let mut mask_changes = 0;
            for trial in 0..4 {
                if trial == 2 {
                    renderer.recover_offscreen()?;
                }
                renderer.draw(&frame, w, h)?;
                let b = renderer.capture(&frame)?.finish(&renderer.device)?;
                let report = compare(&a, &b, None)?;
                assert_eq!(report["changed"], false, "{report}");
                let delta = a
                    .color
                    .as_raw()
                    .iter()
                    .zip(b.color.as_raw())
                    .map(|(x, y)| x.abs_diff(*y))
                    .max()
                    .unwrap();
                peak = peak.max(delta);
                mask_changes += a.ids.iter().zip(&b.ids).filter(|(x, y)| x != y).count();
            }
            assert_eq!(mask_changes, 0);
            println!(
                "backend={} device={} {name} peak={peak} mask_changes={mask_changes}",
                a.metadata["renderer"]["backend"], a.metadata["renderer"]["device"]
            );
        }
        Ok(())
    }

    fn fixture(id: u32, tick: u64) -> Capture {
        let color = RgbaImage::from_pixel(2, 2, Rgba([51, 22, 99, 255]));
        let ids = vec![id, id, 0, 0];
        let depth = vec![0.123_f32, 0.5, 1., 1.];
        let hash = |v: &[u8]| blake3::hash(v).to_hex().to_string();
        let metadata = json!({"width":2,"height":2,"tick":tick,"renderer":{"backend":"Metal"},
        "camera":{"eye":[0,0,2],"target":[0,0,0],"orthographic":false,
            "near_m":0.1,"far_m":100,"view_projection_columns":glam::Mat4::IDENTITY.to_cols_array()},
        "origin":"top_left","schema_version":1,"id_encoding":"rgb_le_u24_zero_is_background",
        "depth_encoding":"device_z_0_to_1_f32le","entities":{(id.to_string()):"box"},
        "pixels":{(id.to_string()):2,"0":2},"buffers_blake3":{
        "color":hash(color.as_raw()),"ids":hash(&ids.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>()),
        "depth":hash(&depth.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>())}});
        Capture {
            color,
            ids,
            depth,
            metadata,
        }
    }

    #[test]
    fn mask_follows_names_and_includes_the_disappearing_footprint() -> Result<()> {
        let a = fixture(23, 1);
        let mut b = fixture(256, 2);
        b.color.put_pixel(1, 1, Rgba([255; 4]));
        assert_eq!(compare(&a, &b, None)?["changed_pixels"], 1);
        assert_eq!(compare(&a, &b, Some("box"))?["changed"], false);
        b.ids.swap(1, 2);
        let d = compare(&a, &b, Some("box"))?;
        assert_eq!(d["compared_pixels"], 3);
        assert_eq!(d["mask_changed_pixels"], 2);
        assert_eq!(d["changed"], true);
        assert_eq!(d["max_channel_delta"], 0);
        b.ids.fill(0);
        b.metadata["entities"] = json!({});
        let d = compare(&a, &b, Some("box"))?;
        assert_eq!(d["changed_fraction"], 1.);
        assert_eq!(d["mask_iou"], 0.);
        assert_eq!(compare(&b, &a, Some("box"))?["left_pixels"], 0);
        assert!(compare(&a, &b, Some("absent")).is_err());
        let mut hidden = fixture(23, 3);
        hidden.ids.fill(0);
        assert_eq!(compare(&hidden, &b, Some("box"))?["comparable"], false);
        Ok(())
    }

    #[test]
    fn tolerance_depends_on_backend_and_requires_fixed_framing() -> Result<()> {
        let a = fixture(1, 10);
        let mut b = fixture(1, 20);
        b.color.get_pixel_mut(0, 0)[1] += 1;
        let d = compare(&a, &b, None)?;
        assert_eq!(d["changed"], false);
        assert_eq!(d["max_channel_delta"], 1);
        assert_eq!(d["rmse"], 0.25);
        b.metadata["renderer"]["backend"] = json!("Vulkan");
        assert_eq!(compare(&a, &b, None)?["changed"], true);
        b.metadata["renderer"]["backend"] = json!("Metal");
        b.color.get_pixel_mut(0, 0)[1] += 1;
        assert_eq!(compare(&a, &b, None)?["changed_pixels"], 1);
        b.metadata["camera"]["view_projection_columns"][0] = json!(1.01);
        assert!(
            compare(&a, &b, None)
                .unwrap_err()
                .to_string()
                .starts_with("E_CAPTURE_FRAMING")
        );
        b.ids.clear();
        assert!(compare(&a, &b, None).is_err());
        Ok(())
    }

    #[test]
    fn all_planes_round_trip_and_corruption_is_rejected() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("frame.png");
        let original = fixture(0x123456, 0);
        original.save(&path)?;
        let loaded = read(&path)?;
        assert_eq!(loaded.depth, original.depth);
        assert_eq!(loaded.ids, original.ids);
        assert_eq!(loaded.color, original.color);
        for ext in ["depth.f32", "ids.png", "depth.png", "png", "json"] {
            let side = path.with_extension(ext);
            fs::write(&side, [])?;
            assert!(read(&path).is_err(), "{ext}");
            original.save(&path)?;
        }
        let mut edited = fixture(0x123456, 0);
        edited.color.get_pixel_mut(0, 0)[2] += 1;
        edited.save(&path)?;
        assert!(
            read(&path)
                .err()
                .unwrap()
                .to_string()
                .contains("color hash")
        );
        original.save(&path)?;
        let mut meta = original.metadata.clone();
        meta["pixels"]["0"] = json!(9);
        fs::write(path.with_extension("json"), serde_json::to_vec(&meta)?)?;
        assert!(read(&path).err().unwrap().to_string().contains("histogram"));
        meta["height"] = json!(u32::MAX);
        fs::write(path.with_extension("json"), serde_json::to_vec(&meta)?)?;
        assert!(read(&path).err().unwrap().to_string().contains("E_LIMIT"));
        original.save(&path)?;
        image::ImageBuffer::from_pixel(2, 2, image::Luma([0_u16]))
            .save(path.with_extension("depth.png"))?;
        assert!(read(&path).err().unwrap().to_string().contains("preview"));
        Ok(())
    }

    #[test]
    fn contact_sheet_labels_ticks_outside_pixels_and_bounds_layout() -> Result<()> {
        let root = tempfile::tempdir()?;
        let out = root.path().join("shots/folha.png");
        let frames = [fixture(19, 0), fixture(19, u64::MAX), fixture(19, 8)];
        assert!(sheet(&[], 1, &out).is_err());
        assert!(sheet(&frames, 0, &out).is_err());
        assert!(sheet(&frames, 17, &out).is_err());
        assert!(!out.exists());
        let report = sheet(&frames, 2, &out)?;
        assert_eq!(report["rows"], 2);
        assert_eq!(report["ticks"], json!([0, u64::MAX, 8]));
        let pixels = image::open(&out)?.into_rgba8();
        assert_eq!(report["width"], pixels.width());
        assert_eq!(report["height"], pixels.height());
        assert_eq!(
            pixels
                .pixels()
                .filter(|p| **p == Rgba([51, 22, 99, 255]))
                .count(),
            12
        );
        assert_eq!(*pixels.get_pixel(22, 22), Rgba([238, 151, 87, 255]));
        let label = |y| image::imageops::crop_imm(&pixels, 82, y, 10, 14).to_image();
        assert_ne!(label(22), label(164));
        Ok(())
    }
}
