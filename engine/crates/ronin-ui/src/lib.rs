//! A straight-alpha sRGB overlay. One anchored layout supplies both raster
//! geometry and input/automation bounds, in physical pixels at the API edge.
mod art;
mod paint;
mod project;
use anyhow::{Result, ensure};
use image::RgbaImage;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    Start,
    Playing,
    Paused,
    Victory,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub screen: Screen,
    pub courtyard: bool,
    pub title: String,
    pub objective: String,
    pub prompt: Option<String>,
    pub inventory: String,
    pub status: Option<String>,
    pub focus: usize,
    pub scale: f32,
}

const TITLE: &str = "Santuário do Ronin";
type Rect = [f32; 4];

struct Node {
    id: &'static str,
    role: &'static str,
    label: String,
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
    fn label(&mut self, id: &'static str, role: &'static str, text: &str, rect: Rect) {
        self.nodes.push(Node {
            id,
            role,
            label: text.into(),
            rect,
            index: None,
            focused: false,
        });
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
        if model.screen == Screen::Playing && !model.courtyard {
            project::hud(&mut out, model);
            return out;
        }
        if model.screen == Screen::Playing {
            out.label(
                "objective",
                "objective",
                &model.objective,
                [28., 27., 356., 78.],
            );
            out.label(
                "inventory",
                "inventory",
                &model.inventory,
                [width - 210., 27., 182., 58.],
            );
            if let Some(text) = &model.prompt {
                out.label(
                    "prompt",
                    "prompt",
                    text,
                    [width * 0.5 - 151., height - 116., 302., 57.],
                );
            }
            out.label(
                "move",
                "hint",
                "WASD   Mover",
                [32., height - 51., 160., 29.],
            );
            out.label(
                "pause",
                "hint",
                "Esc   Pausar",
                [width - 164., height - 51., 132., 29.],
            );
            if let Some(text) = &model.status {
                out.label(
                    "status",
                    "status",
                    text,
                    [width * 0.5 - 210., 124., 420., 45.],
                );
            }
            return out;
        }
        let (x, y) = (width - 250., height * 0.5);
        let first = if !model.courtyard {
            project::heading(&mut out, model, x, y)
        } else {
            match model.screen {
                Screen::Start => {
                    out.label(
                        "title",
                        "heading",
                        &model.title,
                        [x - 174., y - 151., 348., 112.],
                    );
                    16.
                }
                Screen::Paused => {
                    out.label("title", "heading", "Pausa", [x - 170., y - 198., 340., 62.]);
                    out.label(
                        "objective",
                        "objective",
                        &model.objective,
                        [x - 166., y - 128., 332., 35.],
                    );
                    -76.
                }
                Screen::Victory => {
                    out.label(
                        "title",
                        "heading",
                        "Vitória",
                        [x - 174., y - 130., 348., 81.],
                    );
                    out.label(
                        "objective",
                        "objective",
                        &model.objective,
                        [x - 175., y - 29., 350., 45.],
                    );
                    59.
                }
                Screen::Playing => unreachable!(),
            }
        };
        let actions = model.actions();
        let focus = model.focus.min(actions.len() - 1);
        for (index, &action) in actions.iter().enumerate() {
            let label = match action {
                "start" if !model.courtyard => "Jogar",
                "restart" if !model.courtyard => "Reiniciar",
                "start" => "Iniciar jornada",
                "load" => "Carregar partida",
                "resume" => "Continuar",
                "save" => "Salvar partida",
                "restart" => "Recomeçar",
                "quit" => "Sair",
                _ => unreachable!(),
            };
            out.nodes.push(Node {
                id: action,
                role: "button",
                label: label.into(),
                rect: [x - 166., y + first + index as f32 * 57., 332., 51.],
                index: Some(index),
                focused: index == focus,
            });
        }
        if let Some(text) = &model.status {
            out.label("status", "status", text, [x - 185., y + 210., 370., 37.]);
        }
        out.label(
            "navigation",
            "hint",
            "Setas para navegar · Enter para confirmar",
            [x - 173., y + 264., 346., 32.],
        );
        out
    }
}

impl Model {
    pub fn game(game: &ronin_game::Game, screen: Screen) -> Self {
        // The project's entry scene selects the legacy illustrated theme.
        // Opening an alternate scene or copying the project keeps its theme.
        if game.project.scene != "courtyard" {
            return project::model(game, screen);
        }
        let state = &game.state;
        let flags = &state.flags;
        let objective = if flags.victory || screen == Screen::Victory {
            "O selo repousa no altar"
        } else if flags.chest_open {
            "Leve o selo ao altar"
        } else if flags.crossed {
            "Abra o baú"
        } else if flags.gate_open {
            "Atravesse o portão"
        } else if flags.key_taken {
            "Destranque o portão"
        } else {
            "Encontre a chave"
        };
        let inventory = if state.inventory.seal > 0 {
            "Selo"
        } else if state.inventory.key > 0 {
            "Chave"
        } else {
            "Sem itens"
        };
        let prompt = match state.target.as_deref() {
            Some("key") if !flags.key_taken => Some("Pegar a chave"),
            Some("gate_frame") if !flags.gate_open && state.inventory.key > 0 => {
                Some("Destrancar o portão")
            }
            Some("reward_chest") if flags.crossed && !flags.chest_open => Some("Abrir o baú"),
            Some("altar") if state.inventory.seal > 0 && !flags.victory => Some("Entregar o selo"),
            _ => None,
        };
        Self {
            screen,
            courtyard: true,
            title: TITLE.into(),
            objective: state.objective.clone().unwrap_or_else(|| objective.into()),
            prompt: prompt.map(str::to_owned),
            inventory: inventory.into(),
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
        if self.courtyard {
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
                json!({"id":node.id,"role":node.role,"label":node.label,
                "rect":layout.pixels(node),"action":node.index.map(|_|node.id),
                "index":node.index,"focused":node.focused})
            })
            .collect::<Vec<_>>();
        let focus = layout
            .nodes
            .iter()
            .find(|n| n.focused)
            .and_then(|n| n.index);
        json!({"schema_version":1,"id":"hud","role":"screen","screen":self.screen,"width":w,"height":h,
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
