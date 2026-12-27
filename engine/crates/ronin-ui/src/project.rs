//! Project-neutral HUD. The game selects a target and supplies its objective.
//! Keep the same automation and click bounds as the illustrated theme.
use super::{Layout, Model, Rect, Screen, paint::*};
use anyhow::Result;
use image::{Rgba, RgbaImage};

const NIGHT: Color = [12, 23, 36, 255];
const WHITE: Color = [245, 248, 244, 255];
const MUTED: Color = [195, 212, 222, 255];
const MINT: Color = [120, 236, 210, 255];
const SUN: Color = [255, 215, 134, 255];

pub(super) fn model(game: &ronin_game::Game, screen: Screen) -> Model {
    let state = &game.state;
    let prompt = state.target.as_deref().and_then(|id| {
        let interaction = game.world().component(&id.into(), "Interaction").ok()?;
        Some(interaction["action"].as_str()?.to_owned())
    });
    let mut items = state.items.iter().filter(|(_, n)| **n > 0);
    let inventory = if let Some((item, count)) = items.next() {
        let mut text = format!("{} × {count}", item.replace('_', " "));
        let extra = items.count();
        if extra != 0 {
            text.push_str(&format!("   +{extra}"));
        }
        text
    } else {
        String::new()
    };
    Model {
        screen,
        courtyard: false,
        title: game
            .project
            .title
            .as_ref()
            .unwrap_or(&game.project.id)
            .clone(),
        objective: state.objective.clone().unwrap_or_default(),
        prompt,
        inventory,
        status: None,
        focus: 0,
        scale: 1.,
    }
}

pub(super) fn hud(l: &mut Layout, m: &Model) {
    let (w, h) = (l.width, l.height);
    let width = (w - 322.).min(490.);
    l.label("title", "heading", &m.title, [33., 26., width, 28.]);
    if !m.objective.is_empty() {
        l.label(
            "objective",
            "objective",
            &m.objective,
            [33., 56., width, 61.],
        );
    }
    if !m.inventory.is_empty() {
        l.label(
            "inventory",
            "inventory",
            &m.inventory,
            [w - 240., 26., 208., 44.],
        );
    }
    if let Some(text) = &m.prompt {
        l.label(
            "prompt",
            "prompt",
            text,
            [w / 2. - 181., h - 120., 362., 57.],
        );
    }
    l.label("move", "hint", "WASD   Mover", [32., h - 51., 160., 29.]);
    l.label(
        "pause",
        "hint",
        "Esc   Pausar",
        [w - 164., h - 51., 132., 29.],
    );
    if let Some(text) = &m.status {
        l.label("status", "status", text, [w / 2. - 210., 136., 420., 42.]);
    }
}

pub(super) fn heading(l: &mut Layout, m: &Model, x: f32, y: f32) -> f32 {
    let (heading, first) = match m.screen {
        Screen::Start => {
            l.label(
                "title",
                "heading",
                &m.title,
                [x - 194., y - 154., 388., 118.],
            );
            return 16.;
        }
        Screen::Victory => ("Vitória", 54.),
        Screen::Paused => ("Pausa", -76.),
        Screen::Playing => unreachable!(),
    };
    l.label(
        "project",
        "caption",
        &m.title,
        [x - 181., y + first - 176., 362., 30.],
    );
    l.label(
        "title",
        "heading",
        heading,
        [x - 186., y + first - 143., 372., 64.],
    );
    if !m.objective.is_empty() {
        l.label(
            "objective",
            "objective",
            &m.objective,
            [x - 185., y + first - 76., 370., 61.],
        );
    }
    first
}

// Balance long titles and objectives around word boundaries. The last fit
// uses the actual glyph advances so Unicode labels and long IDs also fit.
fn lines(c: &mut Canvas, [x, y, w, h]: Rect, label: &str, size: f32, color: Color, style: Style) {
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

fn star(c: &mut Canvas, x: f32, y: f32, r: f32, tone: Color) {
    for (a, b) in [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)] {
        let at = |u: f32, v: f32| [x + (a * u - b * v) * r, y + (b * u + a * v) * r];
        c.polygon(&[at(0., 0.), at(0.22, -0.22), at(1., 0.)], tone);
        c.polygon(&[at(0., 0.), at(1., 0.), at(0.22, 0.22)], alpha(tone, 145));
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
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let text = &node.label;
        match node.id {
            "title" => {
                let height = if m.objective.is_empty() { 48. } else { 111. };
                strip(c, [x - 15., y - 9., w + 27., height], alpha(NIGHT, 222));
                c.rect([x - 15., y + 1., 3., height - 20.], MINT);
                c.text(node.rect, text, 20., 0.9, MINT, Style::Left);
            }
            "objective" => lines(c, node.rect, text, 25., WHITE, Style::Left),
            "inventory" => {
                strip(c, node.rect, alpha(NIGHT, 227));
                star(c, x + 23., y + h / 2., 12., SUN);
                c.text([x + 44., y, w - 58., h], text, 21., 0.1, WHITE, Style::Left);
            }
            "prompt" => {
                strip(c, node.rect, alpha(NIGHT, 244));
                strip(c, [x + 12., y + 10., 37., 37.], MINT);
                c.text(
                    [x + 12., y + 9., 37., 37.],
                    "E",
                    24.,
                    0.,
                    NIGHT,
                    Style::Strong,
                );
                lines(
                    c,
                    [x + 63., y + 5., w - 78., h - 10.],
                    text,
                    24.,
                    WHITE,
                    Style::Left,
                );
            }
            "move" | "pause" => {
                let (key, label) = text.split_once("   ").unwrap();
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
                c.text(node.rect, text, 20., 0., SUN, Style::Strong);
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
    c.ring([cx, y], r * 1.26, 1., alpha(tone, 135));
    c.ring([cx, y], r * 1.42, 0.7, alpha(tone, 62));
    star(c, cx, y, r, tone);
    for sign in [-1., 1.] {
        c.line(
            [cx + sign * r * 1.53, y],
            [cx + sign * (r * 1.53 + 49.), y],
            1.,
            alpha(tone, 155),
        );
        c.diamond([cx + sign * (r * 1.53 + 52.), y], 2.6, tone);
    }
    for node in &l.nodes {
        let [x, y, w, h] = node.rect;
        let label = &node.label;
        match node.role {
            "heading" => lines(c, node.rect, label, 60., WHITE, Style::Strong),
            "caption" => c.text(node.rect, label, 20., 1.1, tone, Style::Strong),
            "objective" => lines(c, node.rect, label, 22., MUTED, Style::Light),
            "status" => c.text(node.rect, label, 19., 0.2, tone, Style::Strong),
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
