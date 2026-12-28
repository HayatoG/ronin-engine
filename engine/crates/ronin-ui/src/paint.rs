//! Small CPU painter. Coordinates are expressed in the shared logical layout.
//! Shape coverage and glyph coverage both use straight-alpha source over.
use super::Rect;
use ab_glyph::{Font, FontRef, ScaleFont, point};
use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};

pub type Color = [u8; 4];
pub type Point = [f32; 2];
pub const INK: Color = [13, 24, 31, 255];
pub const PAPER: Color = [255, 245, 220, 255];
pub const GOLD: Color = [242, 197, 113, 255];
pub const VERMILION: Color = [208, 56, 41, 255];
pub fn alpha([r, g, b, _]: Color, a: u8) -> Color {
    [r, g, b, a]
}

pub struct Canvas {
    pub image: RgbaImage,
    pub scale: f32,
    font: FontRef<'static>,
}

impl Canvas {
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Self> {
        Ok(Self {
            image: RgbaImage::new(width, height),
            scale,
            font: FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT)
                .context("E_FONT: Ubuntu Light")?,
        })
    }

    #[inline]
    pub fn pixel(&mut self, x: i32, y: i32, source: Color, coverage: f32) {
        if x < 0 || y < 0 || x >= self.image.width() as i32 || y >= self.image.height() as i32 {
            return;
        }
        let a = (coverage * source[3] as f32).round() as u32;
        if a == 0 {
            return;
        }
        let pixel = &mut self.image[(x as u32, y as u32)];
        if a >= 255 || pixel[3] == 0 {
            *pixel = Rgba(alpha(source, a.min(255) as u8));
            return;
        }
        let under = (255 - a) * pixel[3] as u32;
        let total = a * 255 + under;
        for k in 0..3 {
            pixel[k] =
                ((source[k] as u32 * a * 255 + pixel[k] as u32 * under + total / 2) / total) as u8;
        }
        pixel[3] = ((total + 127) / 255) as u8;
    }

    /// Four vertically stratified scanlines and exact horizontal coverage.
    pub fn polygon(&mut self, points: &[Point], color: Color) {
        let s = self.scale;
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for pt in points {
            for k in 0..2 {
                min[k] = min[k].min(pt[k] * s);
                max[k] = max[k].max(pt[k] * s);
            }
        }
        let x0 = (min[0].floor() as i32).max(0);
        let x1 = (max[0].ceil() as i32).min(self.image.width() as i32);
        if x0 >= x1 {
            return;
        }
        let mut intersections = Vec::with_capacity(points.len());
        let mut coverage = vec![0.; (x1 - x0) as usize];
        for y in
            (min[1].floor() as i32).max(0)..(max[1].ceil() as i32).min(self.image.height() as i32)
        {
            coverage.fill(0.);
            for sample in 0..4 {
                let v = (y as f32 + (sample as f32 + 0.5) / 4.) / s;
                intersections.clear();
                let [mut a, mut b] = points[points.len() - 1];
                for &[c, d] in points {
                    if (b <= v && v < d) || (d <= v && v < b) {
                        intersections.push(s * (a + (c - a) * (v - b) / (d - b)));
                    }
                    [a, b] = [c, d];
                }
                intersections.sort_by(f32::total_cmp);
                for &[left, right] in intersections.as_chunks::<2>().0 {
                    for x in (left.floor() as i32).max(x0)..(right.ceil() as i32).min(x1) {
                        let px = x as f32;
                        coverage[(x - x0) as usize] += 0.25 * ((px + 1.).min(right) - px.max(left));
                    }
                }
            }
            for (offset, &a) in coverage.iter().enumerate() {
                self.pixel(x0 + offset as i32, y, color, a);
            }
        }
    }
    pub fn rect(&mut self, [x, y, w, h]: Rect, color: Color) {
        self.polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], color);
    }
    pub fn line(&mut self, [x, y]: Point, [u, v]: Point, width: f32, color: Color) {
        let half = width * 0.5 / (x - u).hypot(y - v).max(0.001);
        let (dx, dy) = ((v - y) * half, (x - u) * half);
        self.polygon(
            &[
                [x + dx, y + dy],
                [u + dx, v + dy],
                [u - dx, v - dy],
                [x - dx, y - dy],
            ],
            color,
        );
    }
    pub fn ring(&mut self, [x, y]: Point, r: f32, thickness: f32, color: Color) {
        let s = self.scale;
        let (cx, cy, r, inner) = (x * s, y * s, r * s, (r - thickness) * s);
        for py in (cy - r - 1.).floor() as i32..=(cy + r).ceil() as i32 {
            let dy = py as f32 + 0.5 - cy;
            for px in (cx - r - 1.).floor() as i32..=(cx + r).ceil() as i32 {
                let dx = px as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let a = (r + 0.5 - dist).min(if inner <= 0. { 1. } else { dist - inner + 0.5 });
                if a > 0. {
                    self.pixel(px, py, color, a.min(1.));
                }
            }
        }
    }
    pub fn diamond(&mut self, [x, y]: Point, r: f32, color: Color) {
        self.polygon(&[[x, y - r], [x + r, y], [x, y + r], [x - r, y]], color);
    }

    pub fn measure(&self, s: &str, size: f32, tracking: f32) -> f32 {
        let f = self.font.as_scaled(size);
        let mut width = 0.;
        let mut prev = None;
        for ch in s.chars() {
            let id = f.glyph_id(ch);
            if let Some(old) = prev {
                width += f.kern(old, id) + tracking;
            }
            width += f.h_advance(id);
            prev = Some(id);
        }
        width
    }

    /// Text is centered unless the alignment is Left. Increase the apparent
    /// weight of short labels with a second, subpixel-offset stroke.
    pub fn text(
        &mut self,
        [x, y, w, h]: Rect,
        label: &str,
        size: f32,
        tracking: f32,
        color: Color,
        style: Style,
    ) {
        if label.is_empty() {
            return;
        }
        let text = label.chars().take(256).collect::<String>();
        let font = self.font.clone();
        let measure = |s: &str| self.measure(s, size, tracking);
        let mut shown = text.as_str();
        let mut shortened;
        let mut width = measure(shown);
        if width > w * 1.32 {
            shortened = String::new();
            for ch in shown.chars() {
                if measure(&shortened) + measure("…") + size > w * 1.24 {
                    break;
                }
                shortened.push(ch);
            }
            shortened.push('…');
            shown = &shortened;
            width = measure(shown);
        }
        let factor = (w / width.max(0.01)).min(1.);
        let s = self.scale;
        let f = font.as_scaled(size * s * factor);
        let mut cursor = (x + if style == Style::Left {
            0.
        } else {
            (w - width * factor) * 0.5
        }) * s;
        let baseline = ((y + h * 0.5) * s + (f.ascent() + f.descent()) * 0.5).round();
        let mut previous = None;
        for ch in shown.chars() {
            let id = f.glyph_id(ch);
            if let Some(prev) = previous {
                cursor += f.kern(prev, id) + tracking * s * factor;
            }
            for layer in 0..if style == Style::Light { 1 } else { 2 } {
                let offset = layer as f32 * (0.028 * size).clamp(0.48, 1.1) * s;
                let glyph = id.with_scale_and_position(f.scale(), point(cursor + offset, baseline));
                if let Some(outline) = font.outline_glyph(glyph) {
                    let min = outline.px_bounds().min;
                    outline.draw(|u, v, a| {
                        self.pixel(min.x as i32 + u as i32, min.y as i32 + v as i32, color, a)
                    });
                }
            }
            cursor += f.h_advance(id);
            previous = Some(id);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Left,
    Strong,
    Light,
}

impl Canvas {
    pub fn icon(&mut self, icon: &super::Icon, [x, y]: Point, [rx, ry]: Point) {
        use super::Layer;
        for layer in icon.layers.iter() {
            match layer {
                Layer::Polygon { points, color } => {
                    let vertices = points
                        .iter()
                        .map(|&[u, v]| [x + rx * f32::from(u) / 100., y + ry * f32::from(v) / 100.])
                        .collect::<Vec<_>>();
                    self.polygon(&vertices, *color);
                }
                Layer::Circle {
                    color,
                    radius,
                    stroke,
                } => {
                    let unit = rx.min(ry) / 100.;
                    self.ring(
                        [x, y],
                        unit * f32::from(*radius),
                        unit * f32::from(stroke.unwrap_or(*radius)),
                        *color,
                    );
                }
            }
        }
    }

    /// Reserve space only when this label actually supplies an icon.
    pub fn with_icon(&mut self, icon: Option<&super::Icon>, [x, y, w, h]: Rect) -> Rect {
        if let Some(icon) = icon {
            self.icon(icon, [x + 12., y + h / 2.], [12., 12.]);
            [x + 34., y, w - 34., h]
        } else {
            [x, y, w, h]
        }
    }
}
