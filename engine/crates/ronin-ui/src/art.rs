//! Original gate crest, hand-lettered title, ink edges and item pictograms.
use super::{Layout, Model, Rect, Screen, TITLE, paint::*};
use anyhow::Result;
use image::{Rgba, RgbaImage};

fn grain(x: u32, y: u32) -> u8 {
    let mut hash = x.wrapping_mul(0x6c8e9cf5) ^ y.wrapping_mul(0x811c9dc5);
    hash = (hash ^ (hash >> 13)).wrapping_mul(0x85ebca6b);
    (hash >> 24) as u8
}

// Broken ink strokes vary along the edge but stay deterministic between
// frames. Keep the middle of the world unobscured during gameplay.
fn panel(c: &mut Canvas, l: &Layout) {
    let s = c.scale;
    let (width, height) = c.image.dimensions();
    for py in 0..height {
        let y = py as f32 / s;
        let v = y / l.height;
        let edge = 495. + (v - 0.5) * 36. + (v * 10.).sin() * 4.;
        let wash = 3.5 * (y * 0.1).sin() + 1.8 * (y * 0.72).sin();
        for px in 0..width {
            let x = (width - px) as f32 / s;
            let mut strength = 0.;
            if x < edge + 55. {
                let bristle =
                    grain((x - edge + 100.).floor().max(0.) as u32, py / 42) as f32 / 255.;
                let d = edge - x + wash + (bristle - 0.5) * 30.;
                strength =
                    ((d + 40.) / 100.).clamp(0., 1.) * 0.46 + ((d + 4.) / 17.).clamp(0., 1.) * 0.54;
            }
            let noise = grain(px, py) / 54;
            let value = ((1. - v) * 6. + (x / 480.).min(1.) * 4.) as u8 + noise;
            let fade = (1. - (x - edge).max(0.) / 240.).clamp(0., 1.);
            let a = (25. + fade * 34. + strength * 188.) as u8;
            c.image[(px, py)] = Rgba([6 + value, 14 + value, 20 + value, a]);
        }
    }
    // Woven wave pattern on the outside edges of the scroll.
    for row in 0..9 {
        let y = l.height + 33. - row as f32 * 21.;
        for col in 0..10 {
            let x = l.width - col as f32 * 51. + (row % 2) as f32 * 25.5;
            if x < l.width - 427. {
                continue;
            }
            let fade = (1. - row as f32 / 9.).powi(2);
            let tone = alpha(GOLD, (fade * 44.) as u8);
            for radius in [7., 12., 17., 22., 27.] {
                let mut previous = [x - radius, y];
                for k in 1..=20 {
                    let angle = k as f32 * std::f32::consts::PI / 20.;
                    let p = [x - radius * angle.cos(), y - radius * angle.sin()];
                    c.line(previous, p, 0.9, tone);
                    previous = p;
                }
            }
        }
    }
}

fn ribbon(c: &mut Canvas, [x, y, w, h]: Rect, tone: Color) {
    let s = c.scale;
    for row in (y * s).floor() as i32..((y + h) * s).ceil() as i32 {
        let n = grain(17, row as u32) as f32 / 255.;
        let v = (row as f32 / s - y) / h;
        let left = x + v * 3. + n * n * 12.;
        let right = x + w - 6. + (n - 0.5) * 16. - v * 4.;
        for col in (x * s).floor() as i32..((x + w) * s).ceil() as i32 {
            let u = col as f32 / s;
            let k = ((u - left).min(right - u) / 9. + 0.58).clamp(0., 1.);
            let amount = k * (0.96 + grain(col as u32, row as u32) as f32 * 0.00015);
            c.pixel(col, row, tone, amount);
        }
    }
}

fn crest(c: &mut Canvas, x: f32, y: f32, k: f32) {
    let at = |a: f32, b: f32| [x + k * a, y + k * b];
    let poly = |c: &mut Canvas, points: &[Point], color| {
        c.polygon(
            &points.iter().map(|&[a, b]| at(a, b)).collect::<Vec<_>>(),
            color,
        )
    };
    c.disk([x, y], 56. * k, VERMILION);
    c.ring([x, y], 61. * k, 0.85 * k, alpha(GOLD, 167));
    c.ring([x, y], 53. * k, 1. * k, alpha(PAPER, 71));
    // Mists passing in front of the setting sun.
    for [a, b, h, length] in [
        [-91., -9., 2.7, 48.],
        [-78., -3., 1.3, 51.],
        [37., 12., 2.8, 54.],
        [30., 17., 1.3, 42.],
        [-88., 24., 1.8, 37.],
    ] {
        c.rect([x + k * a, y + k * b, length * k, h * k], GOLD);
        c.disk(at(a, b + h / 2.), k * h / 2., GOLD);
        c.disk(at(a + length, b + h / 2.), k * h / 2., GOLD);
    }
    poly(
        c,
        &[
            [-52., 23.],
            [-30., 16.],
            [-19., 20.],
            [9., 4.],
            [38., 23.],
            [52., 22.],
            [37., 42.],
            [7., 56.],
            [-18., 53.],
            [-44., 36.],
        ],
        INK,
    );
    poly(
        c,
        &[
            [-46., -27.],
            [-28., -23.],
            [0., -22.],
            [28., -23.],
            [46., -27.],
            [38., -18.],
            [4., -15.],
            [-38., -18.],
        ],
        INK,
    );
    poly(
        c,
        &[
            [-45., -27.],
            [-24., -25.],
            [0., -24.],
            [24., -25.],
            [45., -27.],
            [27., -22.],
            [0., -20.],
            [-28., -22.],
        ],
        GOLD,
    );
    for side in [-1., 1.] {
        poly(
            c,
            &[
                [side * 23., -18.],
                [side * 17., -18.],
                [side * 21., 31.],
                [side * 28., 31.],
            ],
            INK,
        );
    }
    c.rect([x - 33. * k, y - 9. * k, 66. * k, 5. * k], INK);
    c.rect([x - 4. * k, y - 18. * k, 8. * k, 12. * k], INK);
    c.rect([x - 1.75 * k, y - 15. * k, 3.5 * k, 6. * k], GOLD);
    for [a, b, w] in [[-67., -38., 12.], [-86., -30., 8.], [54., -47., 10.]] {
        poly(
            c,
            &[
                [a - w, b - 4.],
                [a - 2., b - 2.],
                [a, b + 1.],
                [a + 3., b - 2.],
                [a + w, b - 3.],
                [a + 2., b + 1.],
                [a, b + 4.],
                [a - 3., b],
            ],
            PAPER,
        );
    }
}

// Five individually constructed inscriptions with broad stems and tapered
// serifs. These coordinates are authored specifically for the title.
fn ronin(c: &mut Canvas, center: f32, top: f32) {
    let x = center - 166.;
    let draw = |c: &mut Canvas, left: f32, p: &[Point], color| {
        c.polygon(
            &p.iter()
                .map(|&[u, v]| [x + left + u, top + v])
                .collect::<Vec<_>>(),
            color,
        )
    };
    let stem = [
        [0., 0.],
        [31., 0.],
        [21., 4.],
        [21., 66.],
        [31., 70.],
        [0., 70.],
        [9., 66.],
        [9., 4.],
    ];
    draw(c, 0., &stem, PAPER);
    draw(
        c,
        0.,
        &[
            [16., 0.],
            [37., 0.],
            [47., 1.],
            [54., 5.],
            [59., 11.],
            [60., 19.],
            [57., 26.],
            [51., 32.],
            [40., 36.],
            [57., 60.],
            [63., 66.],
            [72., 71.],
            [56., 70.],
            [49., 67.],
            [42., 60.],
            [28., 38.],
            [16., 37.],
            [16., 34.],
            [34., 33.],
            [42., 29.],
            [46., 23.],
            [46., 14.],
            [43., 8.],
            [37., 4.],
            [16., 3.],
        ],
        PAPER,
    );
    for (w, h, tone) in [(34., 36., PAPER), (21., 32.5, INK)] {
        let oval = (0..60)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / 60.;
                [34. + w * a.cos() + 2. * a.sin(), 35. + h * a.sin()]
            })
            .collect::<Vec<_>>();
        draw(c, 75., &oval, tone);
    }
    let n = [
        [0., 0.],
        [21., 0.],
        [57., 49.],
        [57., 4.],
        [47., 0.],
        [72., 0.],
        [62., 4.],
        [62., 72.],
        [59., 72.],
        [14., 12.],
        [14., 66.],
        [25., 70.],
        [0., 70.],
        [10., 66.],
        [10., 6.],
    ];
    draw(c, 150., &n, PAPER);
    draw(c, 226., &stem, PAPER);
    draw(c, 261., &n, PAPER);
}

fn divider(c: &mut Canvas, x: f32, y: f32) {
    for d in [-1., 1.] {
        c.line([x + d * 12., y], [x + d * 137., y], 0.8, alpha(GOLD, 165));
        c.diamond([x + d * 139., y], 2., GOLD);
    }
    c.diamond([x, y], 6.2, GOLD);
    c.diamond([x, y], 4.7, INK);
    c.diamond([x, y], 2.5, VERMILION);
}

fn keycap(c: &mut Canvas, [x, y, w, h]: Rect, label: &str) {
    c.rect([x, y, w, h], alpha(PAPER, 230));
    c.rect([x + 1.25, y + 1.25, w - 2.5, h - 2.5], INK);
    c.text([x, y - 1., w, h], label, 17., 0.55, PAPER, Style::Strong);
}

fn item(c: &mut Canvas, x: f32, y: f32, label: &str) {
    match label {
        "Chave" => {
            c.diamond([x - 4., y - 4.], 10., GOLD);
            c.diamond([x - 4., y - 4.], 5.4, INK);
            c.line([x, y], [x + 11., y + 11.], 3., GOLD);
            c.line([x + 7., y + 7.], [x + 3., y + 11.], 2.8, GOLD);
        }
        "Selo" => {
            c.ring([x, y], 12., 2., GOLD);
            c.diamond([x, y], 8., VERMILION);
            c.diamond([x, y], 3., GOLD);
        }
        _ => {
            c.polygon(
                &[
                    [x - 6., y - 10.],
                    [x + 6., y - 10.],
                    [x + 4., y - 5.],
                    [x + 11., y + 4.],
                    [x + 9., y + 10.],
                    [x - 9., y + 10.],
                    [x - 11., y + 4.],
                    [x - 4., y - 5.],
                ],
                GOLD,
            );
            c.rect([x - 7., y - 6., 14., 2.], INK);
            c.diamond([x, y + 3.], 3., INK);
        }
    }
}
fn playing(c: &mut Canvas, l: &Layout) {
    // Floor-facing controls get their own short fade instead of a full bar.
    let s = c.scale;
    let (width, height) = c.image.dimensions();
    for py in ((l.height - 87.) * s).max(0.) as u32..height {
        let v = (1. - (height - py) as f32 / (87. * s)).clamp(0., 1.);
        for px in 0..width {
            let distance = px.min(width - px) as f32 / s;
            let side = (1. - (distance - 164.) / 143.).clamp(0., 1.);
            c.image[(px, py)] = Rgba(alpha(INK, (v * side * 222.) as u8));
        }
    }
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let text = &node.label;
        match node.id {
            "objective" => {
                ribbon(c, node.rect, alpha(INK, 229));
                let (u, v) = (x + 46., y + h / 2.);
                c.diamond([u, v], 24., GOLD);
                c.diamond([u, v], 22.4, INK);
                c.diamond([u, v], 18., VERMILION);
                c.polygon(
                    &[
                        [u - 12., v - 7.],
                        [u, v - 5.],
                        [u + 12., v - 7.],
                        [u + 10., v - 3.],
                        [u - 10., v - 3.],
                    ],
                    PAPER,
                );
                c.rect([u - 8., v, 16., 1.7], PAPER);
                for d in [-1., 1.] {
                    c.line([u + 4.5 * d, v - 3.], [u + 5.5 * d, v + 8.], 2., PAPER);
                }
                c.text(
                    [x + 83., y + 10., w - 102., 22.],
                    "OBJETIVO",
                    15.,
                    2.7,
                    GOLD,
                    Style::Left,
                );
                c.text(
                    [x + 82., y + 31., w - 104., 37.],
                    text,
                    27.,
                    0.25,
                    PAPER,
                    Style::Left,
                );
            }
            "inventory" => {
                ribbon(c, node.rect, alpha(INK, 225));
                item(c, x + 37., y + h / 2., text);
                c.text([x + 60., y, w - 80., h], text, 22., 0.5, PAPER, Style::Left);
            }
            "prompt" => {
                ribbon(c, node.rect, alpha(INK, 242));
                let k = x + 30.;
                c.rect([k, y + 11., 35., 35.], GOLD);
                c.text([k, y + 10., 35., 35.], "E", 24., 0., INK, Style::Strong);
                c.text(
                    [x + 79., y, w - 101., h],
                    text,
                    24.,
                    0.2,
                    PAPER,
                    Style::Left,
                );
            }
            "move" | "pause" => {
                let (key, label, kw) = if node.id == "move" {
                    ("WASD", "Mover", 61.)
                } else {
                    ("Esc", "Pausar", 39.)
                };
                keycap(c, [x, y, kw, h], key);
                c.text(
                    [x + kw + 10., y + 1., w - kw - 9., h],
                    label,
                    20.,
                    0.4,
                    INK,
                    Style::Left,
                );
                c.text(
                    [x + kw + 10., y - 0.6, w - kw - 9., h],
                    label,
                    20.,
                    0.4,
                    PAPER,
                    Style::Left,
                );
            }
            "status" => {
                ribbon(c, node.rect, alpha(INK, 237));
                c.text(
                    [x + 17., y, w - 34., h],
                    text,
                    21.,
                    0.1,
                    GOLD,
                    Style::Strong,
                );
            }
            _ => {}
        }
    }
}

fn menu(c: &mut Canvas, m: &Model, l: &Layout) {
    panel(c, l);
    let (cx, cy) = (l.width - 250., l.height / 2.);
    match m.screen {
        Screen::Paused => crest(c, cx, cy - 245., 0.62),
        Screen::Victory => crest(c, cx, cy - 213., 1.18),
        _ => crest(c, cx, cy - 231., 1.),
    }
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let label = &node.label;
        match node.role {
            "heading" if label == TITLE => {
                c.text(
                    [x, y, w, 27.],
                    "SANTUÁRIO DO",
                    23.,
                    6.3,
                    GOLD,
                    Style::Strong,
                );
                ronin(c, cx, y + 40.);
                divider(c, cx, y + 138.);
            }
            "heading" => {
                c.text(
                    node.rect,
                    &label.to_uppercase(),
                    59.,
                    5.,
                    PAPER,
                    Style::Strong,
                );
            }
            "objective" => {
                c.text(node.rect, label, 24., 0.45, GOLD, Style::Strong);
            }
            "status" => {
                c.text(node.rect, label, 19., 0.28, GOLD, Style::Strong);
            }
            "button" => {
                let (fg, bullet) = if node.focused {
                    ribbon(c, node.rect, GOLD);
                    (INK, VERMILION)
                } else {
                    (PAPER, alpha(GOLD, 210))
                };
                let v = y + h * 0.5;
                c.diamond([x + 34., v], if node.focused { 8. } else { 5. }, bullet);
                c.diamond(
                    [x + 34., v],
                    if node.focused { 3.8 } else { 3. },
                    if node.focused { GOLD } else { INK },
                );
                c.text(
                    [x + 58., y - 0.5, w - 105., h],
                    label,
                    25.,
                    0.55,
                    fg,
                    Style::Left,
                );
                if node.focused {
                    c.line([x + w - 47., v], [x + w - 26., v], 1.6, INK);
                    c.polygon(
                        &[
                            [x + w - 35., v - 6.],
                            [x + w - 23., v],
                            [x + w - 35., v + 6.],
                            [x + w - 32., v],
                        ],
                        INK,
                    );
                }
            }
            "hint" => {
                for (i, d) in [-1., 1.].into_iter().enumerate() {
                    let (a, b) = (x + 13. + 28. * i as f32, y + h / 2.);
                    c.rect([a - 11., b - 11., 22., 22.], alpha(PAPER, 158));
                    c.rect([a - 10., b - 10., 20., 20.], INK);
                    c.line([a, b - d * 6.], [a, b + d * 5.], 1.3, PAPER);
                    c.line([a - 4., b + d], [a, b + d * 5.], 1.3, PAPER);
                    c.line([a + 4., b + d], [a, b + d * 5.], 1.3, PAPER);
                }
                c.text(
                    [x + 61., y, 79., h],
                    "Navegar",
                    18.5,
                    0.2,
                    PAPER,
                    Style::Light,
                );
                keycap(c, [x + 161., y + 3., 62., h - 6.], "Enter");
                c.text(
                    [x + 233., y, 99., h],
                    "Confirmar",
                    18.5,
                    0.2,
                    PAPER,
                    Style::Light,
                );
            }
            _ => {}
        }
    }
}

pub(super) fn render(width: u32, height: u32, m: &Model, l: &Layout) -> Result<RgbaImage> {
    let mut c = Canvas::new(width, height, l.scale)?;
    if m.screen == Screen::Playing {
        playing(&mut c, l);
    } else {
        menu(&mut c, m, l);
    }
    Ok(c.image)
}
