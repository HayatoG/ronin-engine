//! Minimal theme with clipped corners and a high-contrast accent.
//! Keep the same automation and click bounds as the illustrated theme.
use super::{Layout, Model, Rect, Screen, paint::*};
use anyhow::Result;
use image::{Rgba, RgbaImage};

const NIGHT: Color = [12, 23, 36, 255];
const WHITE: Color = [245, 248, 244, 255];
const MUTED: Color = [195, 212, 222, 255];
const MINT: Color = [120, 236, 210, 255];
const SUN: Color = [255, 215, 134, 255];

// Balance long titles and objectives around word boundaries. The last fit
// uses the actual glyph advances so Unicode labels and long IDs also fit.
pub(super) fn lines(
    c: &mut Canvas,
    [x, y, w, h]: Rect,
    label: &str,
    size: f32,
    color: Color,
    style: Style,
) {
    if label.is_empty() {
        return;
    }
    let label = &label[..label
        .char_indices()
        .nth(256)
        .map_or(label.len(), |(i, _)| i)];
    let rows = ((c.measure(label, size, 0.) / w).ceil() as usize).clamp(1, 3);
    let mut chunks = vec![];
    let mut rest = label;
    for n in (2..=rows).rev() {
        let half = rest.chars().count() / n;
        if half == 0 {
            break;
        }
        let at = rest
            .char_indices()
            .enumerate()
            .filter(|(i, (_, c))| c.is_whitespace() && i.abs_diff(half) <= half / 3)
            .min_by_key(|(i, _)| i.abs_diff(half))
            .map(|(_, (byte, _))| byte)
            .or_else(|| rest.char_indices().nth(half).map(|(byte, _)| byte));
        let Some(at) = at else { break };
        let (line, next) = rest.split_at(at);
        chunks.push(line.trim_end());
        rest = next.trim_start();
    }
    chunks.push(rest);
    let widest = chunks
        .iter()
        .map(|s| c.measure(s, size, 0.))
        .fold(1., f32::max);
    let em = (size * (w / widest).min(1.)).min(h / chunks.len() as f32);
    let top = y + (h - chunks.len() as f32 * em) / 2.;
    for (i, text) in chunks.into_iter().enumerate() {
        c.text([x, top + i as f32 * em, w, em], text, em, 0., color, style);
    }
}

fn strip(c: &mut Canvas, [x, y, w, h]: Rect, fill: Color) {
    let d = 7.;
    c.polygon(
        &[
            [x + d, y],
            [x + w, y],
            [x + w, y + h - d],
            [x + w - d, y + h],
            [x, y + h],
            [x, y + d],
        ],
        fill,
    );
}

fn gameplay(c: &mut Canvas, m: &Model, l: &Layout) {
    let mut header = l
        .nodes
        .iter()
        .filter(|n| matches!(n.id, "title" | "objective"));
    if let Some(first) = header.next() {
        let [x, y, w, h] = first.rect;
        let bottom = header.next().map_or(y + h, |row| row.rect[1] + row.rect[3]);
        let height = bottom - y + 20.;
        strip(c, [x - 15., y - 9., w + 27., height], alpha(NIGHT, 222));
        c.rect([x - 15., y + 1., 3., height - 20.], MINT);
    }
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let text = &node.label;
        match node.id {
            "title" => c.text(node.rect, text, 20., 0.9, MINT, Style::Left),
            "objective" => {
                let mut rect = c.with_icon(node.icon.as_ref(), node.rect);
                if let Some(label) = &m.objective_label {
                    c.text(
                        [rect[0], y, rect[2], 18.],
                        label,
                        15.,
                        1.,
                        MINT,
                        Style::Left,
                    );
                    rect[1] += 18.;
                    rect[3] -= 18.;
                }
                lines(c, rect, text, 25., WHITE, Style::Left);
            }
            "inventory" => {
                strip(c, node.rect, alpha(NIGHT, 227));
                let rect = c.with_icon(node.icon.as_ref(), [x + 11., y, w - 25., h]);
                c.text(rect, text, 21., 0.1, WHITE, Style::Left);
            }
            "prompt" => {
                strip(c, node.rect, alpha(NIGHT, 244));
                let left = if let Some(key) = &node.key {
                    strip(c, [x + 12., y + 10., 37., 37.], MINT);
                    c.text(
                        [x + 12., y + 9., 37., 37.],
                        key,
                        24.,
                        0.,
                        NIGHT,
                        Style::Strong,
                    );
                    63.
                } else {
                    15.
                };
                let rect = c.with_icon(
                    node.icon.as_ref(),
                    [x + left, y + 5., w - left - 15., h - 10.],
                );
                lines(c, rect, text, 24., WHITE, Style::Left);
            }
            "move" | "pause" => {
                let Some(key) = &node.key else { continue };
                let label = text;
                let kw = if node.id == "move" { 60. } else { 40. };
                strip(c, [x - 6., y - 5., w, h + 10.], alpha(NIGHT, 214));
                c.rect([x + 3., y + 2., kw, h - 4.], alpha(MUTED, 40));
                c.text([x + 3., y, kw, h], key, 16., 0.2, MINT, Style::Strong);
                c.text(
                    [x + kw + 13., y, w - kw - 20., h],
                    label,
                    18.,
                    0.,
                    WHITE,
                    Style::Left,
                );
            }
            "status" => {
                strip(c, node.rect, alpha(NIGHT, 240));
                let rect = c.with_icon(node.icon.as_ref(), [x + 12., y, w - 24., h]);
                c.text(rect, text, 20., 0., SUN, Style::Strong);
            }
            _ => {}
        }
    }
}

fn menu(c: &mut Canvas, m: &Model, l: &Layout) {
    let tone = if m.screen == Screen::Victory {
        SUN
    } else {
        MINT
    };
    let (cx, cy) = (l.width - 250., l.height / 2.);
    let (width, height) = c.image.dimensions();
    for py in 0..height {
        let dy = (py as f32 / height as f32 - 0.5).abs();
        for px in 0..width {
            let edge = (width - px) as f32 / c.scale;
            let t = ((690. - edge) / 250.).clamp(0., 1.);
            let amount = t * t * (3. - 2. * t);
            let tint = (1. - 2. * dy) * (edge / 500.).min(1.);
            c.image[(px, py)] = Rgba([
                10,
                18 + (8. * tint) as u8,
                31 + (10. * tint) as u8,
                (28. + 211. * amount) as u8,
            ]);
        }
    }
    let (y, r) = match m.screen {
        Screen::Paused => (cy - 276., 16.),
        Screen::Victory => (cy - 200., 43.),
        _ => (cy - 220., 36.),
    };
    if let Some(icon) = &m.emblem {
        c.ring([cx, y], r * 1.26, 1., alpha(tone, 135));
        c.ring([cx, y], r * 1.42, 0.7, alpha(tone, 62));
        c.icon(icon, [cx, y], [r, r]);
        for sign in [-1., 1.] {
            c.line(
                [cx + sign * r * 1.53, y],
                [cx + sign * (r * 1.53 + 49.), y],
                1.,
                alpha(tone, 155),
            );
            c.diamond([cx + sign * (r * 1.53 + 52.), y], 2.6, tone);
        }
    }
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let label = &node.label;
        match node.role {
            "heading" => lines(c, node.rect, label, 60., WHITE, Style::Strong),
            "caption" => c.text(node.rect, label, 20., 1.1, tone, Style::Strong),
            "objective" => lines(c, node.rect, label, 22., MUTED, Style::Light),
            "status" => {
                let rect = c.with_icon(node.icon.as_ref(), node.rect);
                c.text(rect, label, 19., 0.2, tone, Style::Strong);
            }
            "button" => {
                let fg = if node.focused { tone } else { alpha(WHITE, 17) };
                let text = if node.focused { NIGHT } else { WHITE };
                strip(c, node.rect, fg);
                c.text([x + 22., y, w - 65., h], label, 24., 0.2, text, Style::Left);
                if node.focused {
                    let p = [x + w - 22., y + h / 2.];
                    for sign in [-1., 1.] {
                        c.line([p[0] - 7., p[1] + sign * 7.], p, 2.3, NIGHT);
                    }
                }
            }
            "hint" => c.text(node.rect, label, 17., 0.1, MUTED, Style::Light),
            _ => {}
        }
    }
}

pub(super) fn render(w: u32, h: u32, m: &Model, l: &Layout) -> Result<RgbaImage> {
    let mut c = Canvas::new(w, h, l.scale)?;
    if m.screen == Screen::Playing {
        gameplay(&mut c, m, l);
    } else {
        menu(&mut c, m, l);
    }
    Ok(c.image)
}
