//! Flat facets in metres. Each rigid attachment is one mesh, with one
//! primitive per finish. Positions and normals are in attachment-local space.
use glam::Vec3;
use ronin_asset::{Material, Mesh, Primitive};
use std::{collections::BTreeMap, f32::consts::TAU};

pub(super) type Point = [f32; 3];

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Dye {
    Ink,
    Coal,
    Indigo,
    Ocean,
    Sky,
    Crimson,
    Vermilion,
    Wine,
    Gold,
    Bronze,
    Rice,
    Wheat,
    Reed,
    Straw,
    Skin,
    SkinShade,
    Leather,
    Steel,
}

impl Dye {
    pub fn materials() -> Vec<Material> {
        // Artist swatches in sRGB. The runtime reads linear base colour.
        [
            ("Sumi", 0x110f1a, 0., 0.72),
            ("Lacquer", 0x222338, 0.17, 0.37),
            ("Aizome", 0x243065, 0., 0.89),
            ("Midnight blue", 0x334d84, 0., 0.84),
            ("Sky thread", 0x6495b7, 0., 0.72),
            ("Cinnabar", 0xb51f29, 0., 0.81),
            ("Maple red", 0xf13b26, 0., 0.76),
            ("Madder", 0x6c152a, 0.06, 0.54),
            ("Hammered gold", 0xf6bd47, 0.58, 0.32),
            ("Aged bronze", 0xab6524, 0.52, 0.42),
            ("Rice paper", 0xffe9b7, 0., 0.8),
            ("Sunlit straw", 0xf9c664, 0., 0.91),
            ("Split reed", 0xaa5620, 0., 0.92),
            ("Golden straw", 0xe69736, 0., 0.89),
            ("Warm skin", 0xd88a51, 0., 0.76),
            ("Ochre", 0x9f5839, 0., 0.79),
            ("Oiled leather", 0x512937, 0., 0.62),
            ("Blue steel", 0x8fa5b2, 0.67, 0.34),
        ]
        .into_iter()
        .map(|(id, rgb, metallic, roughness): (&str, u32, f32, f32)| {
            let [_, r, g, b] = rgb.to_be_bytes();
            let [r, g, b] =
                [r, g, b].map(|v| ronin_asset::pbr::srgb_to_linear(f32::from(v) / 255.));
            Material {
                id: id.into(),
                base_color: [r, g, b, 1.],
                metallic,
                roughness,
                ..Default::default()
            }
        })
        .collect()
    }
}

#[derive(Default)]
pub(super) struct Model(BTreeMap<Dye, Primitive>);

impl Model {
    pub fn finish(self, id: &str) -> Mesh {
        Mesh {
            id: format!("{id} mesh"),
            primitives: self.0.into_values().collect(),
        }
    }

    fn triangle(&mut self, dye: Dye, a: Vec3, b: Vec3, c: Vec3) {
        let Some(normal) = (b - a).cross(c - a).try_normalize() else {
            return;
        };
        let p = self.0.entry(dye).or_insert_with(|| Primitive {
            material: Some(dye as usize),
            ..Default::default()
        });
        let start = p.positions.len() as u32;
        p.positions.extend([a, b, c].map(|v| v.to_array()));
        p.normals.extend([normal.to_array(); 3]);
        p.indices.extend([start, start + 1, start + 2]);
    }

    fn quad(&mut self, dye: Dye, [a, b, c, d]: [Vec3; 4]) {
        self.triangle(dye, a, b, c);
        self.triangle(dye, a, c, d);
    }

    /// Sweep a closed, elliptical section through (height, X radius, Z radius)
    /// rings in ascending order. Winding gives outward-facing, hard facets.
    pub fn loft(&mut self, dye: Dye, origin: Point, n: usize, rings: &[Point]) {
        let origin = Vec3::from(origin);
        let point = |[y, rx, rz]: Point, i: usize| {
            let (s, c) = angle(i, n).sin_cos();
            origin + Vec3::new(rx * s, y, rz * c)
        };
        for i in 0..n {
            let j = (i + 1) % n;
            for r in rings.windows(2) {
                self.quad(
                    dye,
                    [
                        point(r[0], i),
                        point(r[0], j),
                        point(r[1], j),
                        point(r[1], i),
                    ],
                );
            }
            let bottom = rings[0];
            let top = rings[rings.len() - 1];
            self.triangle(
                dye,
                origin + Vec3::Y * bottom[0],
                point(bottom, j),
                point(bottom, i),
            );
            self.triangle(dye, origin + Vec3::Y * top[0], point(top, i), point(top, j));
        }
    }

    pub fn band(&mut self, dye: Dye, center: Point, size: Point, n: usize) {
        let [x, h, z] = size.map(|v| v * 0.5);
        self.loft(dye, center, n, &[[-h, x, z], [h, x, z]]);
    }

    /// A tapered stave with elliptical section. Ends and orientation are
    /// independent of the character axes, for hat ribs, ties and sword fittings.
    pub fn stave(&mut self, dye: Dye, a: Point, b: Point, radius: [f32; 2], n: usize) {
        let (a, b) = (Vec3::from(a), Vec3::from(b));
        let y = (b - a).normalize();
        let x = if y.z.abs() < 0.98 {
            y.cross(Vec3::Z).normalize()
        } else {
            Vec3::X.cross(y).normalize()
        };
        let z = x.cross(y);
        let offset = |i: usize| {
            let (s, c) = angle(i, n).sin_cos();
            x * (s * radius[0]) + z * (c * radius[1])
        };
        for i in 0..n {
            let (u, v) = (offset(i), offset((i + 1) % n));
            self.quad(dye, [a + u, a + v, b + v, b + u]);
            self.triangle(dye, a, a + v, a + u);
            self.triangle(dye, b, b + u, b + v);
        }
    }

    pub fn strip(&mut self, dye: Dye, a: Point, b: Point, width: f32, depth: f32) {
        self.stave(
            dye,
            a,
            b,
            [
                width * std::f32::consts::FRAC_1_SQRT_2,
                depth * std::f32::consts::FRAC_1_SQRT_2,
            ],
            4,
        );
    }

    /// Solid ribbon following pairs of edges. The visible front is +Z when
    /// the first pair runs left to right and successive pairs move upward.
    pub fn ribbon(&mut self, dye: Dye, pairs: &[[Point; 2]], depth: f32) {
        let d = Vec3::Z * depth;
        let (first, last) = (
            pairs[0].map(Vec3::from),
            pairs[pairs.len() - 1].map(Vec3::from),
        );
        self.quad(dye, [first[0] - d, first[1] - d, first[1], first[0]]);
        self.quad(dye, [last[0], last[1], last[1] - d, last[0] - d]);
        for row in pairs.windows(2) {
            let [a, b] = row[0].map(Vec3::from);
            let [c, e] = row[1].map(Vec3::from);
            self.quad(dye, [a, b, e, c]);
            self.quad(dye, [a - d, c - d, e - d, b - d]);
            self.quad(dye, [a, c, c - d, a - d]);
            self.quad(dye, [b, b - d, e - d, e]);
        }
    }
}

pub(super) fn angle(index: usize, n: usize) -> f32 {
    (index as f32 - 0.5) * TAU / n as f32
}
