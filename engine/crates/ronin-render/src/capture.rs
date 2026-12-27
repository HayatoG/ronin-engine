//! A single GPU copy submission and one asynchronous map per explicit capture.
//! Ordinary presentation never waits for a readback.
use crate::{Frame, Renderer};
use anyhow::{Context, Result, ensure};
use image::{ImageBuffer, Luma, RgbaImage};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::mpsc, time::Duration};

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
        let mut counts = std::collections::BTreeMap::<u32, u64>::new();
        for &id in &ids {
            *counts.entry(id).or_default() += 1;
        }
        for &id in counts.keys() {
            ensure!(
                id == 0
                    || (id <= 0xffffff && self.metadata["entities"].get(id.to_string()).is_some()),
                "E_ID: no binding for pixel {id}"
            );
        }
        self.metadata["pixels"] = json!(counts);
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
impl Capture {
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
