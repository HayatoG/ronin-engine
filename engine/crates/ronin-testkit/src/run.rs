use crate::Scenario;
use anyhow::{Context, Result, ensure};
use ronin_game::Game;
use serde_json::{Value, json};
use std::path::Path;

pub struct Run {
    pub report: Value,
    pub timeline: Vec<Value>,
}
impl Run {
    pub fn play(root: &Path, scenario: &Scenario) -> Result<Self> {
        let game = Game::open(root, &scenario.fixture, scenario.seed)?;
        Self::execute(game, scenario)
    }
    pub fn execute(mut game: Game, scenario: &Scenario) -> Result<Self> {
        ensure!(
            game.tick() == 0 && game.seed == scenario.seed && game.scene == scenario.fixture,
            "E_FIXTURE"
        );
        let frames = scenario.frames()?;
        let mut timeline = Vec::with_capacity(frames.len());
        let mut events = vec![];
        for frame in &frames {
            game.step(frame)?;
            let state = game.snapshot();
            if !game.state.events.is_empty() {
                events.push(json!({"tick":game.tick(),"events":game.state.events,"position":game.state.position}));
            }
            timeline.push(state);
        }
        let mut report = scenario.evaluate(&timeline)?;
        let width = game.level.width();
        let passage = game.level.passages().next().map(|(id, _)| format!("{id}/"));
        let contact = timeline
            .iter()
            .filter(|s| s["flags"]["gate_open"] == true && s["gate_ticks"] == 60)
            .find_map(|s| {
                s["contacts"]
                    .as_array()?
                    .iter()
                    .find(|c| {
                        c.as_str().is_some_and(|name| {
                            passage
                                .as_ref()
                                .is_some_and(|prefix| name.starts_with(prefix))
                        })
                    })
                    .map(|c| json!({"part":c,"tick":s["tick"],"position":s["position"]}))
            });
        let blocked = game.state.flags.gate_open
            && !game.state.flags.crossed
            && width > 0.
            && width < 0.74
            && contact.is_some();
        if blocked && report["ok"] == false {
            report["code"] = json!("E_PASSAGE_BLOCKED");
        }
        report["measurements"] = json!({"clear_width_m":width,"capsule_radius_m":0.35,"margin_per_side_m":0.02,"required_width_m":0.74,"first_gate_contact":contact,"passage_blocked":blocked});
        report["scenario"] = json!(scenario.id);
        report["scene"] = json!(game.scene);
        report["revision"] = json!(game.scene_revision);
        report["seed"] = json!(scenario.seed);
        report["input_hash"] = json!(scenario.input_hash()?);
        report["events"] = json!(events);
        report["final"] = timeline.last().context("E_EMPTY")?.clone();
        Ok(Self { report, timeline })
    }
}
