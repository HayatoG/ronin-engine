use super::Counters;
use anyhow::{Context, Result, ensure};
use image::{ImageReader, RgbaImage};
use ronin_asset::{
    Material,
    pbr::{self, AlphaMode, Filter, TextureSlot, Wrap},
};
use std::{
    collections::{BTreeMap, HashMap},
    io::Cursor,
    sync::{Arc, Weak},
};
use wgpu::{util::DeviceExt, *};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Parameters {
    base: [f32; 4],
    emissive: [f32; 4],
    factors: [f32; 4],
    flags: [f32; 4],
}

struct ImageResource {
    view: TextureView,
    bytes: usize,
}

struct Binding {
    source: Arc<Material>,
    group: BindGroup,
    _images: Vec<Arc<ImageResource>>,
    last: u64,
}

#[derive(Default)]
pub(super) struct Materials {
    rows: Vec<Binding>,
    images: HashMap<(blake3::Hash, bool, bool), Weak<ImageResource>>,
    samplers: BTreeMap<pbr::Sampler, Sampler>,
}

pub(super) fn blended(m: &Material) -> bool {
    m.surface.alpha_mode == AlphaMode::Blend
        || (m.surface.alpha_mode == AlphaMode::Auto && m.base_color[3] < 1.)
}

fn sampler(device: &Device, desc: pbr::Sampler) -> Sampler {
    let wrap = |v| match v {
        Wrap::Repeat => AddressMode::Repeat,
        Wrap::MirroredRepeat => AddressMode::MirrorRepeat,
        Wrap::ClampToEdge => AddressMode::ClampToEdge,
    };
    let filter = |v| {
        if v == Some(Filter::Nearest) {
            FilterMode::Nearest
        } else {
            FilterMode::Linear
        }
    };
    device.create_sampler(&SamplerDescriptor {
        label: Some("PBR sampler"),
        address_mode_u: wrap(desc.wrap_s),
        address_mode_v: wrap(desc.wrap_t),
        mag_filter: filter(desc.mag_filter),
        min_filter: filter(desc.min_filter),
        mipmap_filter: if desc.mip_filter == Some(Filter::Nearest) {
            MipmapFilterMode::Nearest
        } else {
            MipmapFilterMode::Linear
        },
        ..Default::default()
    })
}

// Minification of color maps must average light, not sRGB code values.
fn downsample(src: &RgbaImage, srgb: bool) -> RgbaImage {
    let (w, h) = src.dimensions();
    let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
    RgbaImage::from_fn(dw, dh, |x, y| {
        let mut color = [0.; 4];
        let mut count = 0.;
        for sy in y * h / dh..(y + 1) * h / dh {
            for sx in x * w / dw..(x + 1) * w / dw {
                for (i, channel) in color.iter_mut().enumerate() {
                    let v = src[(sx, sy)][i] as f32 / 255.;
                    *channel += if srgb && i < 3 {
                        pbr::srgb_to_linear(v)
                    } else {
                        v
                    };
                }
                count += 1.;
            }
        }
        image::Rgba(std::array::from_fn(|i| {
            let v = color[i] / count;
            let encoded = if srgb && i < 3 {
                pbr::linear_to_srgb(v)
            } else {
                v
            };
            (encoded * 255.).round() as u8
        }))
    })
}

fn upload(
    device: &Device,
    queue: &Queue,
    bytes: &[u8],
    srgb: bool,
    mips: bool,
) -> Result<ImageResource> {
    let mut pixels = if bytes.is_empty() {
        RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))
    } else {
        let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        let max = device.limits().max_texture_dimension_2d;
        limits.max_image_width = Some(max);
        limits.max_image_height = Some(max);
        limits.max_alloc = Some(256 << 20);
        reader.limits(limits);
        reader
            .decode()
            .context("E_TEXTURE: invalid PBR image")?
            .into_rgba8()
    };
    let (width, height) = pixels.dimensions();
    let mut raw = Vec::new();
    let mut levels = 1;
    while mips && pixels.width().max(pixels.height()) > 1 {
        raw.extend_from_slice(pixels.as_raw());
        pixels = downsample(&pixels, srgb);
        levels += 1;
    }
    if levels == 1 {
        raw = pixels.into_raw();
    } else {
        raw.extend_from_slice(pixels.as_raw());
    }
    let descriptor = TextureDescriptor {
        label: Some("PBR image"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        },
        usage: TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    let texture = device.create_texture_with_data(
        queue,
        &descriptor,
        util::TextureDataOrder::LayerMajor,
        &raw,
    );
    Ok(ImageResource {
        view: texture.create_view(&Default::default()),
        bytes: raw.len(),
    })
}

impl Materials {
    pub fn acquire(
        &mut self,
        device: &Device,
        queue: &Queue,
        layout: &BindGroupLayout,
        m: &Arc<Material>,
        stats: &mut Counters,
    ) -> Result<usize> {
        if let Some((i, row)) = self
            .rows
            .iter_mut()
            .enumerate()
            .find(|(_, r)| Arc::ptr_eq(&r.source, m) || r.source == *m)
        {
            row.last = stats.frames;
            stats.buffer_reuses += 1;
            stats.texture_reuses += 5;
            return Ok(i);
        }
        let s = &m.surface;
        s.validate()?;
        ensure!(
            m.base_color
                .iter()
                .chain([&m.metallic, &m.roughness])
                .all(|v| (0.0..=1.).contains(v)),
            "E_MATERIAL: invalid metallic-roughness factors"
        );
        let mut images = Vec::new();
        let mut samplers = Vec::new();
        let slots: [(_, Option<&TextureSlot>); 5] = [
            (true, s.base_color_texture.as_ref()),
            (false, s.metallic_roughness_texture.as_ref()),
            (false, s.normal_texture.as_ref()),
            (false, s.occlusion_texture.as_ref()),
            (true, s.emissive_texture.as_ref()),
        ];
        for (srgb, slot) in slots {
            let bytes = slot.map_or(&[][..], |slot| slot.image.bytes.as_ref());
            let desc = slot.map(|s| s.sampler).unwrap_or_default();
            let mips = desc.mip_filter.is_some();
            let key = (blake3::hash(bytes), srgb, mips);
            let image = if let Some(existing) = self.images.get(&key).and_then(Weak::upgrade) {
                stats.texture_reuses += 1;
                existing
            } else {
                let image = Arc::new(upload(device, queue, bytes, srgb, mips)?);
                stats.texture_decodes += u64::from(!bytes.is_empty());
                stats.upload(image.bytes as u64);
                self.images.insert(key, Arc::downgrade(&image));
                stats.texture_allocations += 1;
                image
            };
            images.push(image);
            samplers.push(
                self.samplers
                    .entry(desc)
                    .or_insert_with(|| sampler(device, desc))
                    .clone(),
            );
        }
        let [r, g, b] = s.emissive;
        let params = Parameters {
            base: m.base_color,
            emissive: [r, g, b, 0.],
            factors: [
                m.metallic,
                m.roughness,
                if s.normal_texture.is_some() {
                    s.normal_scale
                } else {
                    0.
                },
                s.occlusion_strength,
            ],
            flags: [
                if s.alpha_mode == AlphaMode::Mask {
                    s.alpha_cutoff
                } else {
                    -1.
                },
                s.double_sided as u8 as f32,
                blended(m) as u8 as f32,
                0.,
            ],
        };
        let buffer = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("surface factors"),
            contents: bytemuck::bytes_of(&params),
            usage: BufferUsages::UNIFORM,
        });
        stats.buffer_allocations += 1;
        stats.upload(buffer.size());
        let mut entries = vec![BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }];
        for (i, (image, sampler)) in images.iter().zip(&samplers).enumerate() {
            entries.push(BindGroupEntry {
                binding: 1 + i as u32 * 2,
                resource: BindingResource::TextureView(&image.view),
            });
            entries.push(BindGroupEntry {
                binding: 2 + i as u32 * 2,
                resource: BindingResource::Sampler(sampler),
            });
        }
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("surface"),
            layout,
            entries: &entries,
        });
        self.rows.push(Binding {
            source: m.clone(),
            group,
            _images: images,
            last: stats.frames,
        });
        Ok(self.rows.len() - 1)
    }
    pub fn group(&self, index: usize) -> &BindGroup {
        &self.rows[index].group
    }
    pub fn prune(&mut self, frame: u64) {
        self.rows.retain(|r| frame - r.last <= 120);
        self.images.retain(|_, image| image.strong_count() > 0);
    }
    pub fn bytes(&self) -> usize {
        self.rows.len() * size_of::<Parameters>()
            + self
                .images
                .values()
                .filter_map(Weak::upgrade)
                .map(|i| i.bytes)
                .sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mipmaps_respect_srgb_and_linear_channels() {
        let img = RgbaImage::from_raw(2, 1, vec![0, 0, 0, 0, 255, 255, 255, 255]).unwrap();
        assert_eq!(downsample(&img, true)[(0, 0)].0, [188, 188, 188, 128]);
        assert_eq!(downsample(&img, false)[(0, 0)].0, [128; 4]);
    }
}
