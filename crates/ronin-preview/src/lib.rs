//! Offscreen orthographic inspection of posed triangles. NDC is right and up,
//! with 0 at the near plane. Mask images use the same viewport as the colour.
use anyhow::{Context, Result, bail, ensure};
use glam::{Vec2, Vec3};
use image::{GrayImage, Luma, Rgb, RgbImage, Rgba, RgbaImage};
use std::sync::Arc;

mod shading;
use shading::{Lighting, background, encode, sample};

#[derive(Debug, Clone)]
pub struct Triangle {
    pub positions: [[f32; 3]; 3],
    /// Linear base colour and coverage.
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// 1..=0xffffff. Zero denotes empty background.
    pub id: u32,
    pub uv: [[f32; 2]; 3],
    /// sRGB RGB, linear alpha. UV origin is the top left.
    pub texture: Option<Arc<RgbaImage>>,
}

impl Default for Triangle {
    fn default() -> Self {
        Self {
            positions: [[0.; 3]; 3],
            color: [1.; 4],
            metallic: 0.,
            roughness: 0.65,
            id: 1,
            uv: [[0.; 2]; 3],
            texture: None,
        }
    }
}

#[derive(Debug)]
pub struct Frame {
    pub color: RgbaImage,
    /// Near surfaces are bright. Zero denotes background.
    pub depth: GrayImage,
    /// Low, middle and high byte of the visible ID in R, G and B.
    pub ids: RgbImage,
    /// Geometric world-space normals remapped from [-1,1] to [0,255].
    pub normals: RgbImage,
}

pub fn bounds(tris: &[Triangle]) -> Result<[[f32; 3]; 2]> {
    ensure!(!tris.is_empty(), "E_PREVIEW: empty geometry");
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = -min;
    for p in tris.iter().flat_map(|t| t.positions).map(Vec3::from_array) {
        ensure!(p.is_finite(), "E_PREVIEW: invalid position");
        min = min.min(p);
        max = max.max(p);
    }
    Ok([min.to_array(), max.to_array()])
}

#[derive(Clone, Copy)]
struct Camera {
    center: Vec3,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    scale: f32,
    depth: f32,
}

impl Camera {
    fn view(name: &str, bounds: [[f32; 3]; 2]) -> Result<Self> {
        let direction = match name {
            "front" => Vec3::Z,
            "side" => Vec3::X,
            "top" => Vec3::Y,
            "iso" => Vec3::new(1., 0.78, 1.40),
            _ => bail!("E_VIEW: expected front, side, top or iso"),
        };
        Self::new(direction, bounds)
    }

    fn new(direction: Vec3, bounds: [[f32; 3]; 2]) -> Result<Self> {
        let [lo, hi] = bounds.map(Vec3::from_array);
        let half = (hi - lo) * 0.5;
        ensure!(
            half.is_finite() && half.min_element() >= 0.,
            "E_BOUNDS: invalid preview bounds"
        );
        let eye = direction.normalize();
        let axis = if eye.y.abs() > 0.999 {
            -Vec3::Z
        } else {
            Vec3::Y
        };
        let right = axis.cross(eye).normalize();
        let up = eye.cross(right);
        let extent = right.abs().dot(half).max(up.abs().dot(half));
        let depth = eye.abs().dot(half).max(half.max_element() * 0.5);
        let scale = 0.86 / extent.max(half.max_element() * 1e-4);
        ensure!(
            scale.is_finite() && depth.is_finite() && depth > 0.,
            "E_BOUNDS: empty volume"
        );
        Ok(Self {
            center: lo + half,
            eye,
            right,
            up,
            scale,
            depth: 0.46 / depth,
        })
    }

    fn project(&self, p: Vec3) -> Vec3 {
        let d = p - self.center;
        Vec3::new(
            self.right.dot(d) * self.scale,
            self.up.dot(d) * self.scale,
            0.5 - self.eye.dot(d) * self.depth,
        )
    }

    fn screen(&self, positions: [Vec3; 3], size: u32) -> [Vec3; 3] {
        let half = size as f32 * 0.5;
        positions.map(|p| {
            let ndc = self.project(p);
            Vec3::new((1. + ndc.x) * half, (1. - ndc.y) * half, ndc.z)
        })
    }
}

fn geometry(t: &Triangle) -> Result<([Vec3; 3], Vec3)> {
    ensure!(
        t.positions
            .iter()
            .flatten()
            .chain(t.uv.iter().flatten())
            .all(|v| v.is_finite()),
        "E_PREVIEW: nonfinite vertex"
    );
    ensure!(
        t.color
            .iter()
            .chain([&t.metallic, &t.roughness])
            .all(|x| (0.0..=1.0).contains(x)),
        "E_PREVIEW: invalid material"
    );
    ensure!(
        t.texture
            .as_ref()
            .is_none_or(|i| i.width() > 0 && i.height() > 0),
        "E_TEXTURE: empty texture"
    );
    let [a, b, c] = t.positions.map(Vec3::from_array);
    let n = (b - a)
        .cross(c - a)
        .try_normalize()
        .context("E_PREVIEW: degenerate triangle")?;
    Ok(([a, b, c], n))
}

/// Interleaved NDC xyz, world normal xyz, linear RGBA, metallic and roughness.
/// The GPU adapter consumes the same camera and posed geometry as the CPU.
pub fn gpu_vertices(
    tris: &[Triangle],
    view: &str,
    bounds: [[f32; 3]; 2],
) -> Result<Vec<[f32; 12]>> {
    let camera = Camera::view(view, bounds)?;
    let n = tris.len().checked_mul(3).context("E_LIMIT: vertices")?;
    ensure!(n <= 15_000_000, "E_LIMIT: triangles");
    let mut data = Vec::with_capacity(n);
    for t in tris {
        let (points, n) = geometry(t)?;
        for point in points {
            let p = camera.project(point);
            ensure!(p.is_finite(), "E_PREVIEW: projection overflow");
            let [r, g, b, a] = t.color;
            data.push([
                p.x,
                p.y,
                p.z,
                n.x,
                n.y,
                n.z,
                r,
                g,
                b,
                a,
                t.metallic,
                t.roughness,
            ]);
        }
    }
    Ok(data)
}

struct Raster {
    x: std::ops::Range<u32>,
    y: std::ops::Range<u32>,
    base: Vec2,
    dx: Vec2,
    dy: Vec2,
    z: Vec3,
}

impl Raster {
    fn new([a, b, c]: [Vec3; 3], size: u32) -> Option<Self> {
        let ab = (b - a).truncate();
        let ac = (c - a).truncate();
        let det = ab.perp_dot(ac);
        if !det.is_finite() || det.abs() < 1e-8 {
            return None;
        }
        let min = a.min(b).min(c).max(Vec3::ZERO).floor();
        let max = a.max(b).max(c).min(Vec3::splat(size as f32)).ceil();
        let x = min.x as u32..max.x as u32;
        let y = min.y as u32..max.y as u32;
        if x.is_empty() || y.is_empty() {
            return None;
        }
        Some(Self {
            x,
            y,
            base: a.truncate(),
            dx: Vec2::new(ac.y, -ab.y) / det,
            dy: Vec2::new(-ac.x, ab.x) / det,
            z: Vec3::new(a.z, b.z, c.z),
        })
    }

    fn at(&self, p: Vec2) -> Option<(Vec3, f32)> {
        let d = p - self.base;
        let uv = self.dx * d.x + self.dy * d.y;
        let w = Vec3::new(1. - uv.x - uv.y, uv.x, uv.y);
        if w.min_element() < -1e-6 {
            return None;
        }
        let z = self.z.dot(w);
        (0.0..=1.0).contains(&z).then_some((w, z))
    }
}

#[derive(Clone, Copy)]
struct Fragment {
    color: Vec3,
    depth: f32,
}
#[derive(Clone)]
struct Pixel {
    samples: [Fragment; 4],
    depth: f32,
    id: u32,
    normal: Vec3,
}

const OFFSETS: [Vec2; 4] = [
    Vec2::new(0.375, 0.125),
    Vec2::new(0.875, 0.375),
    Vec2::new(0.125, 0.625),
    Vec2::new(0.625, 0.875),
];

/// Four rotated coverage samples per pixel. Translucent faces use a
/// back-to-front centroid sort. Depth, normal and ID resolve to the nearest
/// covered sample and are never blended across object boundaries.
pub fn render(
    tris: &[Triangle],
    view: &str,
    size: u32,
    bounds: [[f32; 3]; 2],
    selection: Option<u32>,
) -> Result<Frame> {
    render_checked(tris, view, size, bounds, selection, || Ok(()))
}
pub fn render_checked(
    tris: &[Triangle],
    view: &str,
    size: u32,
    bounds: [[f32; 3]; 2],
    selection: Option<u32>,
    check: impl Fn() -> Result<()>,
) -> Result<Frame> {
    ensure!(
        (1..=2048).contains(&size),
        "E_LIMIT: expected preview side in 1..=2048"
    );
    ensure!(
        !tris.is_empty() && tris.len() <= 5_000_000,
        "E_LIMIT: expected 1..=5000000 triangles"
    );
    let camera = Camera::view(view, bounds)?;
    let mut order = Vec::with_capacity(tris.len());
    for (i, t) in tris.iter().enumerate() {
        if i.is_multiple_of(256) {
            check()?;
        }
        ensure!(
            (1..=0xff_ffff).contains(&t.id),
            "E_PREVIEW: ID must fit nonzero RGB"
        );
        let (points, _) = geometry(t)?;
        let z = points.into_iter().map(|p| camera.project(p).z).sum::<f32>();
        ensure!(z.is_finite(), "E_PREVIEW: projection overflow");
        order.push((i, z));
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let color = background(x, y, size);
            pixels.push(Pixel {
                samples: [Fragment {
                    color,
                    depth: f32::INFINITY,
                }; 4],
                depth: f32::INFINITY,
                id: 0,
                normal: Vec3::ZERO,
            });
        }
    }
    for (i, _) in order {
        check()?;
        let t = &tris[i];
        let (points, normal) = geometry(t)?;
        let Some(r) = Raster::new(camera.screen(points, size), size) else {
            continue;
        };
        let light = Lighting::new(normal, camera.eye, t.metallic, t.roughness);
        let uv = t.uv.map(Vec2::from_array);
        for y in r.y.clone() {
            for x in r.x.clone() {
                let pixel = &mut pixels[(y * size + x) as usize];
                for (frag, offset) in pixel.samples.iter_mut().zip(OFFSETS) {
                    let Some((w, z)) = r.at(Vec2::new(x as f32, y as f32) + offset) else {
                        continue;
                    };
                    if z >= frag.depth {
                        continue;
                    }
                    let material = sample(t, uv[0] * w.x + uv[1] * w.y + uv[2] * w.z);
                    if material.w <= 0. {
                        continue;
                    }
                    let mut color = light.shade(material.truncate());
                    if selection == Some(t.id) {
                        color = color.lerp(Vec3::new(1., 0.54, 0.08), 0.23);
                    }
                    frag.color = frag.color.lerp(color, material.w);
                    frag.depth = z;
                    if z < pixel.depth {
                        pixel.depth = z;
                        pixel.normal = normal;
                        pixel.id = t.id;
                    }
                }
            }
        }
    }
    let mut frame = Frame {
        color: RgbaImage::new(size, size),
        depth: GrayImage::new(size, size),
        ids: RgbImage::new(size, size),
        normals: RgbImage::new(size, size),
    };
    for y in 0..size {
        for x in 0..size {
            let pixel = &pixels[(y * size + x) as usize];
            let linear = pixel.samples.iter().map(|s| s.color).sum::<Vec3>() * 0.25;
            let [r, g, b] = encode(linear);
            frame.color.put_pixel(x, y, Rgba([r, g, b, 255]));
            if pixel.id == 0 {
                continue;
            }
            let [lo, mid, hi, _] = pixel.id.to_le_bytes();
            frame.ids.put_pixel(x, y, Rgb([lo, mid, hi]));
            frame.normals.put_pixel(
                x,
                y,
                Rgb(pixel
                    .normal
                    .to_array()
                    .map(|n| ((n + 1.) * 127.5).round() as u8)),
            );
            frame
                .depth
                .put_pixel(x, y, Luma([1 + ((1. - pixel.depth) * 254.).round() as u8]));
            if selection == Some(pixel.id)
                && [
                    (x.saturating_sub(1), y),
                    (x + 1, y),
                    (x, y.saturating_sub(1)),
                    (x, y + 1),
                ]
                .iter()
                .any(|&(u, v)| {
                    u >= size || v >= size || pixels[(v * size + u) as usize].id != pixel.id
                })
            {
                frame.color.put_pixel(x, y, Rgba([255, 205, 101, 255]));
            }
        }
    }
    Ok(frame)
}
