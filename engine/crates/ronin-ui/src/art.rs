//! Illustrated theme with ink edges and optional project artwork.
use super::{Layout, Model, Rect, Screen, paint::*};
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

fn playing(c: &mut Canvas, m: &Model, l: &Layout) {
    // Floor-facing controls get their own short fade instead of a full bar.
    let s = c.scale;
    let (width, height) = c.image.dimensions();
    for py in ((l.height - 87.) * s).max(0.) as u32..height {
        let v = (1. - (height - py) as f32 / (87. * s)).clamp(0., 1.);
        for px in 0..width {
            if (px < width / 2 && m.hints.movement.is_none())
                || (px >= width / 2 && m.hints.pause.is_none())
            {
                continue;
            }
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
                let left = if let Some(icon) = &node.icon {
                    c.icon(icon, [x + 46., y + h / 2.], [24., 24.]);
                    82.
                } else {
                    24.
                };
                let top = if let Some(label) = &m.objective_label {
                    c.text(
                        [x + left + 1., y + 10., w - left - 20., 22.],
                        label,
                        15.,
                        2.7,
                        GOLD,
                        Style::Left,
                    );
                    31.
                } else {
                    10.
                };
                c.text(
                    [x + left, y + top, w - left - 22., h - top - 10.],
                    text,
                    27.,
                    0.25,
                    PAPER,
                    Style::Left,
                );
            }
            "inventory" => {
                ribbon(c, node.rect, alpha(INK, 225));
                let rect = c.with_icon(node.icon.as_ref(), [x + 25., y, w - 45., h]);
                c.text(rect, text, 22., 0.5, PAPER, Style::Left);
            }
            "prompt" => {
                ribbon(c, node.rect, alpha(INK, 242));
                let left = if let Some(key) = &node.key {
                    c.rect([x + 30., y + 11., 35., 35.], GOLD);
                    c.text(
                        [x + 30., y + 10., 35., 35.],
                        key,
                        24.,
                        0.,
                        INK,
                        Style::Strong,
                    );
                    79.
                } else {
                    24.
                };
                let rect = c.with_icon(node.icon.as_ref(), [x + left, y, w - left - 22., h]);
                c.text(rect, text, 24., 0.2, PAPER, Style::Left);
            }
            "move" | "pause" => {
                let kw = if node.id == "move" { 61. } else { 39. };
                let label = text;
                let Some(key) = &node.key else { continue };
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
                let rect = c.with_icon(node.icon.as_ref(), [x + 17., y, w - 34., h]);
                c.text(rect, text, 21., 0.1, GOLD, Style::Strong);
            }
            _ => {}
        }
    }
}

fn menu(c: &mut Canvas, m: &Model, l: &Layout) {
    panel(c, l);
    let (cx, cy) = (l.width - 250., l.height / 2.);
    if let Some(icon) = &m.emblem {
        let (y, scale) = match m.screen {
            Screen::Paused => (cy - 245., 0.62),
            Screen::Victory => (cy - 213., 1.18),
            _ => (cy - 231., 1.),
        };
        c.icon(icon, [cx, y], [96. * scale, 62. * scale]);
    }
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let label = &node.label;
        match node.role {
            "heading" if m.screen == Screen::Start => {
                if let Some(icon) = &node.icon {
                    if let Some((prefix, _)) = label.rsplit_once(' ') {
                        c.text(
                            [x, y, w, 27.],
                            &prefix.to_uppercase(),
                            23.,
                            6.3,
                            GOLD,
                            Style::Strong,
                        );
                    }
                    c.icon(icon, [cx, y + 76.], [166., 36.]);
                } else {
                    super::project::lines(
                        c,
                        node.rect,
                        &label.to_uppercase(),
                        60.,
                        PAPER,
                        Style::Strong,
                    );
                }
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
                let rect = c.with_icon(node.icon.as_ref(), node.rect);
                c.text(rect, label, 19., 0.28, GOLD, Style::Strong);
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
            "hint" => c.text(node.rect, label, 18.5, 0.2, PAPER, Style::Light),
            _ => {}
        }
    }
}

pub(super) fn render(width: u32, height: u32, m: &Model, l: &Layout) -> Result<RgbaImage> {
    let mut c = Canvas::new(width, height, l.scale)?;
    if m.screen == Screen::Playing {
        playing(&mut c, m, l);
    } else {
        menu(&mut c, m, l);
    }
    Ok(c.image)
}
