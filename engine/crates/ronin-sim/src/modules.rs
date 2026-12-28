//! Native modules use the same tick transaction as the script adapter.
//! A session owns its simulation, its module and all of its subscriptions.
use crate::{Event, Phase, Simulation, TickContext};
use anyhow::{Result, ensure};
use ronin_core::InputFrame;
use std::collections::BTreeSet;

pub const MODULE_API_MAJOR: u32 = 2;

/// State modified during a tick belongs in TickContext so failed ticks can roll back.
pub trait Module {
    fn api_major(&self) -> u32;
    fn initialize(
        &mut self,
        simulation: &mut Simulation,
        subscriptions: &mut Subscriptions,
    ) -> Result<()>;
    fn update(&self, phase: Phase, tick: &mut TickContext<'_>) -> Result<()>;
    fn on_event(&self, event: &Event, tick: &mut TickContext<'_>) -> Result<()>;
    /// Called once for each attempted initialization, including a partially initialized candidate.
    fn shutdown(&mut self) {}
}

#[derive(Default)]
pub struct Subscriptions(BTreeSet<String>);

impl Subscriptions {
    pub fn listen(&mut self, name: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "E_EVENT: empty subscription");
        self.0.insert(name.to_owned());
        Ok(())
    }
}

pub struct ModuleSession {
    simulation: Simulation,
    module: Box<dyn Module>,
    subscriptions: Subscriptions,
}

impl ModuleSession {
    pub fn start(simulation: Simulation, module: impl Module + 'static) -> Result<Self> {
        ensure!(
            module.api_major() == MODULE_API_MAJOR,
            "E_MODULE_VERSION: expected {MODULE_API_MAJOR}"
        );
        let mut candidate = Self {
            simulation,
            module: Box::new(module),
            subscriptions: Subscriptions::default(),
        };
        candidate
            .module
            .initialize(&mut candidate.simulation, &mut candidate.subscriptions)?;
        Ok(candidate)
    }

    /// Prepare the next game independently. A failed start drops only the candidate.
    pub fn replace(&mut self, simulation: Simulation, module: impl Module + 'static) -> Result<()> {
        let candidate = Self::start(simulation, module)?;
        *self = candidate;
        Ok(())
    }

    pub fn simulation(&self) -> &Simulation {
        &self.simulation
    }

    pub fn step(&mut self, input: &InputFrame) -> Result<()> {
        let module = &self.module;
        let subscriptions = &self.subscriptions.0;
        self.simulation.step_with(input, |phase, tick| {
            // The scheduler has merged external, timer and contact events in stable order.
            // Snapshot the audience to avoid reentrant delivery within a callback.
            if phase == Phase::PostPhysics && !subscriptions.is_empty() {
                let pending: Vec<_> = tick
                    .events()
                    .iter()
                    .filter(|e| subscriptions.contains(&e.name))
                    .cloned()
                    .collect();
                for event in pending {
                    module.on_event(&event, tick)?;
                }
            }
            module.update(phase, tick)
        })
    }
}

impl Drop for ModuleSession {
    fn drop(&mut self) {
        self.module.shutdown();
    }
}
