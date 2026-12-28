//! Data shared by project files and HUDs. No scene, simulation or renderer handles.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Minimal,
    Illustrated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hint {
    pub key: String,
    pub text: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hints {
    pub movement: Option<Hint>,
    pub pause: Option<Hint>,
    pub interact: Option<String>,
    pub navigation: Option<String>,
}

/// Button captions can change independently of the semantic action IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Menu {
    pub start: String,
    pub resume: String,
    pub load: String,
    pub save: String,
    pub restart: String,
    pub quit: String,
    pub paused: String,
    pub victory: String,
}

impl Default for Menu {
    fn default() -> Self {
        Self {
            start: "Jogar".into(),
            resume: "Continuar".into(),
            load: "Carregar partida".into(),
            save: "Salvar partida".into(),
            restart: "Reiniciar".into(),
            quit: "Sair".into(),
            paused: "Pausa".into(),
            victory: "Vitória".into(),
        }
    }
}

/// Ordered RGBA layers in a centered, normalized box (-100..100 on each axis).
/// Integer coordinates bound the painter's work even for untrusted projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Layer {
    Polygon {
        color: [u8; 4],
        #[schemars(length(min = 3, max = 96))]
        points: Vec<[i8; 2]>,
    },
    Circle {
        color: [u8; 4],
        radius: u8,
        /// Omit to fill the disk.
        stroke: Option<u8>,
    },
}
