//! A single GPU copy submission and one asynchronous map per explicit capture.
//! Ordinary presentation never waits for a readback.
use crate::{Frame, Renderer};
use anyhow::{Context, Result, ensure};
use image::{ImageBuffer, Luma, RgbaImage};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, sync::mpsc, time::Duration};

pub struct Pending {
    buffer: wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
    ready: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    stride: u32,
    width: u32,
    height: u32,
    metadata: Value,
}
pub struct Capture {
    pub color: RgbaImage,
    pub ids: Vec<u32>,
    pub depth: Vec<f32>,
    pub metadata: Value,
}
impl Renderer {
    pub fn capture(&self, frame: &Frame) -> Result<Pending> {
        let device = &self.device;
        let (color, ids, depth) = self.targets();
        let (width, height) = (color.width(), color.height());
        ensure!(
            width > 0 && height > 0 && width <= 8192 && height <= 8192,
            "E_LIMIT: capture extent"
        );
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let plane = u64::from(stride) * u64::from(height);
        ensure!(
            plane * 3 <= device.limits().max_buffer_size,
            "E_LIMIT: readback buffer"
        );
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ronin explicit frame capture"),
            size: plane * 3,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        for (index, texture) in [color, ids, depth].into_iter().enumerate() {
            ensure!(
                texture.size() == color.size(),
                "E_RENDER: mismatched target size"
            );
            let mut source = texture.as_image_copy();
            if index == 2 {
                source.aspect = wgpu::TextureAspect::DepthOnly;
            }
            encoder.copy_texture_to_buffer(
                source,
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: index as u64 * plane,
                        bytes_per_row: Some(stride),
                        rows_per_image: Some(height),
                    },
                },
                color.size(),
            );
        }
        let submission = self.queue.submit([encoder.finish()]);
        let (tx, ready) = mpsc::sync_channel(1);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        let camera = frame.camera;
        let metadata = json!({"schema_version":1,"width":width,"height":height,"tick":frame.tick,"renderer":self.metrics(),
            "camera":{"eye":camera.eye.to_array(),"target":camera.target.to_array(),"orthographic":camera.orthographic,
                "view_projection_columns":camera.view_proj.to_cols_array(),"near_m":crate::camera::NEAR,"far_m":crate::camera::FAR},
            "origin":"top_left","depth_encoding":"device_z_0_to_1_f32le","id_encoding":"rgb_le_u24_zero_is_background",
            "entities":frame.ids,"culled":frame.culled,"shadows":frame.shadows});
        Ok(Pending {
            buffer,
            submission,
            ready,
            stride,
            width,
            height,
            metadata,
        })
    }
}
impl Pending {
    pub fn finish(mut self, device: &wgpu::Device) -> Result<Capture> {
        device.poll(wgpu::PollType::Wait {
            submission_index: Some(self.submission),
            timeout: Some(Duration::from_secs(20)),
        })?;
        self.ready
            .recv_timeout(Duration::from_secs(2))
            .context("E_RENDER: map callback timeout")??;
        let mapped = self.buffer.slice(..).get_mapped_range()?;
        let mut bytes = Vec::with_capacity((self.width * self.height * 12) as usize);
        for row in mapped.chunks_exact(self.stride as usize) {
            bytes.extend_from_slice(&row[..(self.width * 4) as usize]);
        }
        drop(mapped);
        self.buffer.unmap();
        let plane = (self.width * self.height * 4) as usize;
        let depth = bytes[2 * plane..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        let ids = bytes[plane..2 * plane]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        ensure!(
            depth.iter().all(|z| (0.0..=1.0).contains(z)),
            "E_DEPTH: invalid values"
        );
        measure(&mut self.metadata, &ids, self.width, self.height)?;
        self.metadata["buffers_blake3"] = json!({"color":blake3::hash(&bytes[..plane]).to_hex().to_string(),"ids":blake3::hash(&bytes[plane..2*plane]).to_hex().to_string(),"depth":blake3::hash(&bytes[2*plane..]).to_hex().to_string()});
        bytes.truncate(plane);
        let color = RgbaImage::from_raw(self.width, self.height, bytes)
            .context("E_RENDER: color buffer incomplete")?;
        Ok(Capture {
            color,
            ids,
            depth,
            metadata: self.metadata,
        })
    }
}
#[derive(Default, Clone, Copy)]
struct Area {
    pixels: u64,
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Area {
    /// Half-open pixel bounds. Count coverage separately from box area to
    /// exclude holes and intervening objects from the visible fraction.
    fn run(&mut self, x: u32, end: u32, y: u32) {
        if self.pixels == 0 {
            self.left = x;
            self.top = y;
        }
        self.pixels += u64::from(end - x);
        self.left = self.left.min(x);
        self.right = self.right.max(end);
        self.bottom = y + 1;
    }

    fn describe(self, entity: &str, id: Option<u32>, total: usize) -> Value {
        let rect = (self.pixels > 0).then(|| {
            [
                self.left,
                self.top,
                self.right - self.left,
                self.bottom - self.top,
            ]
        });
        json!({"entity":entity,"id":id,"pixels":self.pixels,"visible":self.pixels>0,
            "fraction":self.pixels as f64 / total.max(1) as f64, "rect":rect})
    }
}

/// Summarize the resolved ID plane before the HUD. This records pixel facts
/// only. Zero pixels by itself cannot establish occlusion or frustum status.
fn measure(metadata: &mut Value, ids: &[u32], width: u32, height: u32) -> Result<()> {
    ensure!(
        width > 0 && height > 0 && ids.len() as u64 == u64::from(width) * u64::from(height),
        "E_ID: incomplete ID plane"
    );
    let mut areas = BTreeMap::<u32, Area>::new();
    for (y, row) in ids.chunks_exact(width as usize).enumerate() {
        let mut start = 0;
        while start < row.len() {
            let id = row[start];
            let mut end = start + 1;
            while end < row.len() && row[end] == id {
                end += 1;
            }
            areas
                .entry(id)
                .or_default()
                .run(start as u32, end as u32, y as u32);
            start = end;
        }
    }
    let bindings = metadata["entities"]
        .as_object()
        .context("E_ID: missing bindings")?;
    let mut counts = BTreeMap::new();
    let mut visible_ids = Vec::new();
    let mut visible_entities = Vec::new();
    for (&id, area) in &areas {
        counts.insert(id, area.pixels);
        if id == 0 {
            continue;
        }
        ensure!(id <= 0xffffff, "E_ID: pixel {id} exceeds RGB24");
        let name = bindings
            .get(&id.to_string())
            .and_then(Value::as_str)
            .with_context(|| format!("E_ID: no binding for pixel {id}"))?;
        visible_ids.push(id);
        visible_entities.push(name);
    }
    let mut visibility = serde_json::Map::new();
    for (number, name) in bindings {
        let id = number.parse::<u32>().context("E_ID: invalid object ID")?;
        if id == 0 {
            continue;
        }
        let entity = name.as_str().context("E_ID: invalid entity name")?;
        let area = areas.get(&id).copied().unwrap_or_default();
        visibility.insert(
            entity.to_owned(),
            area.describe(entity, Some(id), ids.len()),
        );
    }
    let names = json!(visible_entities);
    metadata["pixels"] = json!(counts);
    metadata["visible_ids"] = json!(visible_ids);
    metadata["visible_entities"] = names;
    metadata["visibility"] = Value::Object(visibility);
    metadata["rect_encoding"] = json!("xywh_pixels_top_left");
    Ok(())
}

impl Capture {
    /// Return exact pixel coverage and the tight [x, y, width, height] in
    /// top-left pixels. Missing bindings have a null ID, empty masks a null rect.
    pub fn visibility(&self, entity: &str) -> Value {
        if let Some(row) = self.metadata["visibility"].get(entity) {
            return row.clone();
        }
        // Captures assembled from older sidecars may only have the ID table.
        let id = self.metadata["entities"].as_object().and_then(|bindings| {
            bindings
                .iter()
                .find(|(_, name)| name.as_str() == Some(entity))
                .and_then(|(id, _)| id.parse::<u32>().ok())
                .filter(|id| *id != 0)
        });
        let mut area = Area::default();
        if let Some(id) = id
            && self.color.width() > 0
        {
            let width = self.color.width() as usize;
            for (index, &value) in self.ids.iter().enumerate() {
                if value == id {
                    let x = (index % width) as u32;
                    area.run(x, x + 1, (index / width) as u32);
                }
            }
        }
        area.describe(entity, id, self.ids.len())
    }

    pub fn save(&self, path: &Path) -> Result<Value> {
        ensure!(
            path.extension().is_some_and(|e| e == "png"),
            "E_USAGE: expected output .png"
        );
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let (w, h) = self.color.dimensions();
        let ids = path.with_extension("ids.png");
        let z = path.with_extension("depth.f32");
        let grayscale = path.with_extension("depth.png");
        let details = path.with_extension("json");
        self.color.save(path)?;
        let mask = RgbaImage::from_fn(w, h, |x, y| {
            let [r, g, b, _] = self.ids[(y * w + x) as usize].to_le_bytes();
            image::Rgba([r, g, b, 255])
        });
        mask.save(&ids)?;
        let depth = ImageBuffer::<Luma<u16>, Vec<u16>>::from_fn(w, h, |x, y| {
            Luma([(self.depth[(y * w + x) as usize] * 65535.).round() as u16])
        });
        depth.save(&grayscale)?;
        fs::write(
            &z,
            self.depth
                .iter()
                .flat_map(|z| z.to_le_bytes())
                .collect::<Vec<_>>(),
        )?;
        fs::write(&details, serde_json::to_vec_pretty(&self.metadata)?)?;
        Ok(
            json!({"ok":true,"artifacts":[path,ids,grayscale,z,details],"metrics":self.metadata["renderer"],"tick":self.metadata["tick"]}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_area_and_rect_use_only_visible_pixels_in_top_left_coordinates() -> Result<()> {
        let mut capture = Capture {
            color: RgbaImage::new(5, 3),
            ids: vec![0, 9, 0, 0, 0, 2, 0, 0, 9, 0, 2, 0, 9, 0, 2],
            depth: vec![1.; 15],
            metadata: json!({"tick":71,"width":5,"height":3,
                "entities":{"2":"edge","9":"actor/hat","14":"hidden"}}),
        };
        let legacy = capture.visibility("actor/hat");
        measure(&mut capture.metadata, &capture.ids, 5, 3)?;
        let info = &capture.metadata;
        assert_eq!(info["tick"], 71);
        assert_eq!(info["pixels"], json!({"0":9,"2":3,"9":3}));
        assert_eq!(info["visible_ids"], json!([2, 9]));
        assert_eq!(info["visible_entities"], json!(["edge", "actor/hat"]));
        assert_eq!(capture.visibility("edge")["rect"], json!([0, 1, 5, 2]));
        let hat = capture.visibility("actor/hat");
        assert_eq!(hat, legacy);
        assert_eq!(hat["rect"], json!([1, 0, 3, 3]));
        assert_eq!(hat["pixels"], 3);
        assert_eq!(hat["fraction"], 0.2);
        assert_eq!(hat["visible"], true);
        for (name, id) in [("hidden", json!(14)), ("missing", Value::Null)] {
            let item = capture.visibility(name);
            assert_eq!(item["id"], id);
            assert_eq!(item["pixels"], 0);
            assert_eq!(item["fraction"], 0.);
            assert_eq!(item["visible"], false);
            assert!(item["rect"].is_null());
        }
        Ok(())
    }

    #[test]
    fn full_plane_background_and_binding_errors() -> Result<()> {
        let mut metadata = json!({"entities":{"42":"wall"}});
        measure(&mut metadata, &[42; 6], 3, 2)?;
        assert_eq!(metadata["visibility"]["wall"]["rect"], json!([0, 0, 3, 2]));
        assert_eq!(metadata["visibility"]["wall"]["fraction"], 1.);
        measure(&mut metadata, &[0; 6], 3, 2)?;
        assert_eq!(metadata["visible_ids"], json!([]));
        assert_eq!(metadata["visibility"]["wall"]["pixels"], 0);
        assert!(measure(&mut metadata, &[42, 7], 2, 1).is_err());
        assert!(measure(&mut metadata, &[1 << 24], 1, 1).is_err());
        assert!(measure(&mut metadata, &[42], 2, 1).is_err());
        Ok(())
    }
}
