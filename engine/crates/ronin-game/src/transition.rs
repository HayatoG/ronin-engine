//! Exclusive ownership suspends the source until activation or cancellation.
//! The candidate never mutates its predecessor or a save file.
use super::Game;
use anyhow::{Context, Result, ensure};
use ronin_core::InputFrame;
use ronin_world::Command;
use serde_json::json;

#[must_use = "dropping a prepared transition cancels it"]
pub struct Transition<'a> {
    source: &'a mut Game,
    candidate: Game,
}

impl Transition<'_> {
    pub fn destination(&self) -> &str {
        &self.candidate.scene
    }

    pub fn activate(self) {
        *self.source = self.candidate;
    }

    pub fn cancel(self) {}
}

impl Game {
    pub fn prepare_transition(&mut self, action: &str) -> Result<Transition<'_>> {
        let route = self
            .project
            .routes
            .get(action)
            .filter(|r| r.from == self.scene)
            .context("E_ROUTE: unknown action in current scene")?;
        // Recheck content even if the old game has an in-memory copy of the assets.
        let mut next = Self::open(&self.project.root, &route.to, self.seed)?;
        ensure!(
            self.project.revision == next.project.revision,
            "E_ROUTE: content changed during play"
        );
        let player = "player".into();
        let mut world = next.world().fork()?;
        let mut pose = world.transform(&player)?;
        pose.translation = route.spawn;
        world.queue(Command::SetTransform(player, pose));
        world.flush()?;
        next.state.position = route.spawn;
        next.state.items.clone_from(&self.state.items);
        next.state.custom_flags.clone_from(&self.state.custom_flags);
        next.state.script_state.clone_from(&self.state.script_state);
        next.state.project(&world, self.tick())?;
        next.sim = self.sim.enter_scene(
            world,
            json!({"revision":next.scene_revision,"game":next.state}),
        )?;
        Ok(Transition {
            source: self,
            candidate: next,
        })
    }

    pub fn step(&mut self, input: &InputFrame) -> Result<()> {
        if self.project.routes.is_empty() {
            return self.step_local(input);
        }
        let mut actions =
            self.project.routes.iter().filter(|(action, route)| {
                route.from == self.scene && self.sim.pressed(input, action)
            });
        let Some((action, _)) = actions.next() else {
            return self.step_local(input);
        };
        ensure!(actions.next().is_none(), "E_ROUTE: ambiguous transition");
        let action = action.clone();
        let mut prepared = self.prepare_transition(&action)?;
        prepared.candidate.step_local(input)?;
        prepared.activate();
        Ok(())
    }
}
