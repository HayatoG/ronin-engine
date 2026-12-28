//! A complete headless game using only the public simulation API.
use anyhow::Result;
use ronin_sim::{
    Event, Phase, Simulation, TickContext,
    modules::{MODULE_API_MAJOR, Module, ModuleSession, Subscriptions},
};

struct Counter;

impl Module for Counter {
    fn api_major(&self) -> u32 {
        MODULE_API_MAJOR
    }
    fn initialize(&mut self, _: &mut Simulation, subscriptions: &mut Subscriptions) -> Result<()> {
        subscriptions.listen("point")
    }
    fn update(&self, phase: Phase, tick: &mut TickContext<'_>) -> Result<()> {
        if phase == Phase::Input && tick.edges.pressed.contains("score") {
            tick.emit(0, "player".into(), "point", 1.into())?;
        }
        Ok(())
    }
    fn on_event(&self, event: &Event, tick: &mut TickContext<'_>) -> Result<()> {
        let score = &mut tick.scripts()["score"];
        *score = (score.as_u64().unwrap_or(0) + event.data.as_u64().unwrap_or(0)).into();
        Ok(())
    }
}

fn main() -> Result<()> {
    let mut game = ModuleSession::start(Simulation::new(48291)?, Counter)?;
    let mut input = ronin_core::InputFrame::default();
    input.held.insert("score".into());
    game.step(&input)?;
    game.step(&input)?;
    let state = game.simulation().logical_state();
    assert_eq!(state.scripts()["score"], 1);
    println!("{}", state.scripts());
    Ok(())
}
