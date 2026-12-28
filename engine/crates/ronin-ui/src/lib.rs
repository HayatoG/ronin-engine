//! A straight-alpha sRGB overlay. One anchored layout supplies both raster
//! geometry and input/automation bounds, in physical pixels at the API edge.
mod art;
mod paint;
mod project;
use anyhow::{Result, ensure};
use image::RgbaImage;
pub use ronin_core::presentation::{Hint, Hints, Layer, Menu, Theme};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    Start,
    Playing,
    Paused,
    Victory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub id: String,
    pub layers: Arc<Vec<Layer>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub text: String,
    pub icon: Option<Icon>,
}

impl Label {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            icon: None,
        }
    }
}

/// Complete display state. Rendering, automation and input share this value.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub screen: Screen,
    pub theme: Theme,
    pub title: Option<String>,
    pub emblem: Option<Icon>,
    pub lettering: Option<Icon>,
    pub menu: Menu,
    pub hints: Hints,
    pub objective_label: Option<String>,
    pub objective: Option<Label>,
    pub prompt: Option<Label>,
    pub inventory: Option<Label>,
    pub status: Option<Label>,
    pub focus: usize,
    pub scale: f32,
}

type Rect = [f32; 4];

struct Node {
    id: &'static str,
    role: &'static str,
    label: String,
    icon: Option<Icon>,
    key: Option<String>,
    rect: Rect,
    index: Option<usize>,
    focused: bool,
}
struct Layout {
    scale: f32,
    width: f32,
    height: f32,
    nodes: Vec<Node>,
}

impl Layout {
    fn pixels(&self, node: &Node) -> Rect {
        node.rect.map(|n| n * self.scale)
    }
    fn label(&mut self, id: &'static str, role: &'static str, text: &str, rect: Rect) -> &mut Node {
        self.nodes.push(Node {
            id,
            role,
            label: text.into(),
            icon: None,
            key: None,
            rect,
            index: None,
            focused: false,
        });
        self.nodes.last_mut().unwrap()
    }
    fn slot(&mut self, id: &'static str, label: &Option<Label>, rect: Rect) {
        if let Some(label) = label {
            self.label(id, id, &label.text, rect)
                .icon
                .clone_from(&label.icon);
        }
    }
    fn hud(&mut self, m: &Model) {
        let (w, h) = (self.width, self.height);
        let illustrated = m.theme == Theme::Illustrated;
        let (inventory, prompt, status) = if illustrated {
            self.slot("objective", &m.objective, [28., 27., 356., 78.]);
            (
                [w - 210., 27., 182., 58.],
                [w / 2. - 151., h - 116., 302., 57.],
                [w / 2. - 210., 124., 420., 45.],
            )
        } else {
            let width = (w - 322.).min(490.);
            if let Some(title) = &m.title {
                self.label("title", "heading", title, [33., 26., width, 28.]);
            }
            let top = if m.title.is_some() { 56. } else { 26. };
            self.slot("objective", &m.objective, [33., top, width, 61.]);
            (
                [w - 240., 26., 208., 44.],
                [w / 2. - 181., h - 120., 362., 57.],
                [w / 2. - 210., 136., 420., 42.],
            )
        };
        self.slot("inventory", &m.inventory, inventory);
        if let Some(label) = &m.prompt {
            let node = self.label("prompt", "prompt", &label.text, prompt);
            node.key.clone_from(&m.hints.interact);
            node.icon.clone_from(&label.icon);
        }
        for (id, hint, rect) in [
            ("move", &m.hints.movement, [32., h - 51., 160., 29.]),
            ("pause", &m.hints.pause, [w - 164., h - 51., 132., 29.]),
        ] {
            if let Some(hint) = hint {
                self.label(id, "hint", &hint.text, rect).key = Some(hint.key.clone());
            }
        }
        self.slot("status", &m.status, status);
    }
    fn heading(&mut self, m: &Model, x: f32, y: f32) -> f32 {
        let illustrated = m.theme == Theme::Illustrated;
        if m.screen == Screen::Start {
            if let Some(title) = &m.title {
                let rect = if illustrated {
                    [x - 174., y - 151., 348., 112.]
                } else {
                    [x - 194., y - 154., 388., 118.]
                };
                let node = self.label("title", "heading", title, rect);
                if illustrated {
                    node.icon.clone_from(&m.lettering);
                }
            }
            return 16.;
        }
        let (title, first) = match m.screen {
            Screen::Paused => (&m.menu.paused, -76.),
            Screen::Victory => (&m.menu.victory, if illustrated { 59. } else { 54. }),
            _ => unreachable!(),
        };
        let (heading, objective) = if !illustrated {
            if let Some(name) = &m.title {
                self.label(
                    "project",
                    "caption",
                    name,
                    [x - 181., y + first - 176., 362., 30.],
                );
            }
            (
                [x - 186., y + first - 143., 372., 64.],
                [x - 185., y + first - 76., 370., 61.],
            )
        } else if m.screen == Screen::Paused {
            (
                [x - 170., y - 198., 340., 62.],
                [x - 166., y - 128., 332., 35.],
            )
        } else {
            (
                [x - 174., y - 130., 348., 81.],
                [x - 175., y - 29., 350., 45.],
            )
        };
        self.label("title", "heading", title, heading);
        if let Some(label) = &m.objective {
            self.label("objective", "objective", &label.text, objective);
        }
        first
    }
    fn new(model: &Model, w: u32, h: u32) -> Self {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let requested = if model.scale.is_finite() {
            model.scale.clamp(0.75, 1.65)
        } else {
            1.
        };
        // Preserve space for every action when text is enlarged. Smaller
        // windows shrink the design grid as a whole, including hit targets.
        let cap = if model.screen == Screen::Playing {
            (w / 720.).min(h / 390.)
        } else {
            (w / 880.).min(h / 630.)
        };
        let scale = (((w / 1080.).min(h / 720.)) * requested).min(cap);
        let (width, height) = (w / scale, h / scale);
        let mut out = Self {
            scale,
            width,
            height,
            nodes: vec![],
        };
        if model.screen == Screen::Playing {
            out.hud(model);
            return out;
        }
        let (x, y) = (width - 250., height * 0.5);
        let first = out.heading(model, x, y);
        let actions = model.actions();
        let focus = model.focus.min(actions.len() - 1);
        for (index, &action) in actions.iter().enumerate() {
            let label = match action {
                "start" => &model.menu.start,
                "load" => &model.menu.load,
                "resume" => &model.menu.resume,
                "save" => &model.menu.save,
                "restart" => &model.menu.restart,
                "quit" => &model.menu.quit,
                _ => unreachable!(),
            };
            out.nodes.push(Node {
                id: action,
                role: "button",
                label: label.clone(),
                icon: None,
                key: None,
                rect: [x - 166., y + first + index as f32 * 57., 332., 51.],
                index: Some(index),
                focused: index == focus,
            });
        }
        out.slot("status", &model.status, [x - 185., y + 210., 370., 37.]);
        if let Some(text) = &model.hints.navigation {
            out.label("navigation", "hint", text, [x - 173., y + 264., 346., 32.]);
        }
        out
    }
}

impl Model {
    pub fn new(screen: Screen) -> Self {
        Self {
            screen,
            theme: Theme::default(),
            title: None,
            emblem: None,
            lettering: None,
            menu: Menu::default(),
            hints: Hints::default(),
            objective_label: None,
            objective: None,
            prompt: None,
            inventory: None,
            status: None,
            focus: 0,
            scale: 1.,
        }
    }
    pub fn actions(&self) -> &'static [&'static str] {
        match self.screen {
            Screen::Start => &["start", "load", "quit"],
            Screen::Playing => &[],
            Screen::Paused => &["resume", "save", "load", "restart", "quit"],
            Screen::Victory => &["restart", "quit"],
        }
    }
    pub fn render(&self, w: u32, h: u32) -> Result<RgbaImage> {
        ensure!(
            w > 0 && h > 0 && w.max(h) <= 8192 && u64::from(w) * u64::from(h) <= 1 << 25,
            "E_RESOLUTION: invalid UI size"
        );
        let layout = Layout::new(self, w, h);
        if self.theme == Theme::Illustrated {
            art::render(w, h, self, &layout)
        } else {
            project::render(w, h, self, &layout)
        }
    }
    pub fn tree(&self, w: u32, h: u32) -> Value {
        let layout = Layout::new(self, w, h);
        let children = layout
            .nodes
            .iter()
            .map(|node| {
                let label = match (&node.key, node.role) {
                    (Some(key), "hint") => format!("{key}   {}", node.label),
                    _ => node.label.clone(),
                };
                json!({"id":node.id,"role":node.role,"label":label,
                "key":node.key,"icon":node.icon.as_ref().map(|i|&i.id),
                "rect":layout.pixels(node),"action":node.index.map(|_|node.id),
                "index":node.index,"focused":node.focused})
            })
            .collect::<Vec<_>>();
        let focus = layout
            .nodes
            .iter()
            .find(|n| n.focused)
            .and_then(|n| n.index);
        let emblem = self
            .emblem
            .as_ref()
            .filter(|_| self.screen != Screen::Playing);
        json!({"theme":self.theme,"emblem":emblem.map(|i|&i.id),"schema_version":1,"id":"hud","role":"screen","screen":self.screen,"width":w,"height":h,
            "units":"pixels","origin":"top_left","rect_format":"xywh","scale":layout.scale,
            "focus":focus,"actions":self.actions(),"children":children})
    }
    pub fn hit(&self, w: u32, h: u32, x: f32, y: f32) -> Option<usize> {
        if !(0.0..w as f32).contains(&x) || !(0.0..h as f32).contains(&y) {
            return None;
        }
        let layout = Layout::new(self, w, h);
        layout.nodes.iter().find_map(|node| {
            let index = node.index?;
            let [left, top, width, height] = layout.pixels(node);
            ((left..left + width).contains(&x) && (top..top + height).contains(&y)).then_some(index)
        })
    }
}

#[cfg(test)]
mod tests;
