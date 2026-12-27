//! Linear-light filtering and a compact studio-light approximation. The
//! directional highlights use Schlick Fresnel with GGX and Smith masking.
use super::Triangle;
use glam::{Vec2, Vec3, Vec4};
use std::sync::OnceLock;

fn linear_rgb() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let s = i as f32 / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

pub(super) fn sample(t: &Triangle, uv: Vec2) -> Vec4 {
    let base = Vec4::from_array(t.color);
    let Some(image) = &t.texture else { return base };
    let (w, h) = image.dimensions();
    let scale = Vec2::new(w as f32, h as f32);
    let texel = (uv - uv.floor()) * scale - 0.5;
    let frac = texel - texel.floor();
    let [x, y] = texel.floor().to_array().map(|v| v as i64);
    let lut = linear_rgb();
    let at = |i: i64, j: i64| {
        let u = i.rem_euclid(i64::from(w)) as u32;
        let v = j.rem_euclid(i64::from(h)) as u32;
        let [r, g, b, a] = image.get_pixel(u, v).0;
        Vec4::new(
            lut[r as usize],
            lut[g as usize],
            lut[b as usize],
            f32::from(a) / 255.,
        )
    };
    let row = |j| at(x, j).lerp(at(x + 1, j), frac.x);
    base * row(y).lerp(row(y + 1), frac.y)
}

pub(super) fn encode(color: Vec3) -> [u8; 3] {
    color.to_array().map(|v| {
        // Soft shoulder retains coloured specular detail on light materials.
        let linear = if v <= 0.8 {
            v
        } else {
            1. - 0.2 * (-5. * (v - 0.8)).exp()
        };
        let s = if linear <= 0.0031308 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1. / 2.4) - 0.055
        };
        (s * 255.).round() as u8
    })
}

pub(super) fn background(x: u32, y: u32, side: u32) -> Vec3 {
    let screen = (Vec2::new(x as f32, y as f32) + 0.5) / side as f32;
    let falloff = (1. - (screen - Vec2::new(0.47, 0.36)).length_squared() * 1.6).max(0.);
    Vec3::new(0.0052, 0.009, 0.016) + Vec3::new(0.018, 0.026, 0.038) * falloff
}

pub(super) struct Lighting {
    gain: Vec3,
    specular: Vec3,
}

impl Lighting {
    pub(super) fn new(normal: Vec3, eye: Vec3, metal: f32, rough: f32) -> Self {
        // Double-sided diagnostic shading. The normal pass keeps the actual winding.
        let n = if normal.dot(eye) < 0. {
            -normal
        } else {
            normal
        };
        let ndv = n.dot(eye).max(0.001);
        let sky = 0.5 + 0.5 * n.y;
        let ambient = Vec3::new(0.18, 0.145, 0.125).lerp(Vec3::new(0.32, 0.37, 0.45), sky);
        let mut gain =
            ambient * (1. - metal) + Vec3::splat((0.28 + 0.34 * sky) * (1. - rough * 0.35) * metal);
        let mut specular = Vec3::new(0.09, 0.14, 0.21) * (1. - ndv).powi(4);
        let alpha2 = rough.max(0.35).powi(4);
        let k = (rough + 1.).powi(2) / 8.;
        let smith = |x: f32| x / (x * (1. - k) + k);
        for (dir, energy) in [
            (Vec3::new(-0.6, 1., 0.74), Vec3::new(1.25, 1.12, 0.96)),
            (Vec3::new(0.95, 0.38, -0.52), Vec3::new(0.48, 0.63, 0.86)),
            (Vec3::new(0.38, 0.32, 1.), Vec3::new(0.29, 0.28, 0.27)),
        ] {
            let l = dir.normalize();
            let ndl = n.dot(l).max(0.);
            if ndl == 0. {
                continue;
            }
            let h = (eye + l).normalize();
            let fresnel = (1. - eye.dot(h).clamp(0., 1.)).powi(5);
            let ggx = alpha2 / (n.dot(h).max(0.).powi(2) * (alpha2 - 1.) + 1.).powi(2);
            let highlight = (ggx * smith(ndv) * smith(ndl) / (4. * ndv)).min(2.5);
            gain += energy
                * ((1. - metal) * ndl * (1. - fresnel) * 0.92 + highlight * (1. - fresnel) * metal);
            specular += energy * highlight * (fresnel + (1. - fresnel) * 0.04 * (1. - metal));
        }
        Self { gain, specular }
    }

    pub(super) fn shade(&self, base: Vec3) -> Vec3 {
        base * self.gain + self.specular
    }
}
