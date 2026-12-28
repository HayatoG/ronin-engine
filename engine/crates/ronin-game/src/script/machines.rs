//! An entity owns its listener and its pending edge. Only the tick barrier
//! publishes writes, including the activation of the previous tick's edge.
use super::{emit, identifier};
use crate::Progress;
use anyhow::{Context, Result, ensure};
use ronin_core::EntityId;
use ronin_sim::TickContext;
use ronin_world::{Command, Spawn, Transform, World};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Batch {
    enabled: bool,
    components: BTreeMap<EntityId, Value>,
    dirty: BTreeSet<EntityId>,
    reserved: BTreeSet<EntityId>,
}

impl Batch {
    pub fn read(major: u32, world: &World) -> Result<Self> {
        let mut components = BTreeMap::new();
        if major == 2 {
            for id in world.query("StateMachine")? {
                components.insert(id.clone(), world.component(&id, "StateMachine")?.clone());
            }
        }
        Ok(Self {
            enabled: major == 2,
            components,
            dirty: BTreeSet::new(),
            reserved: BTreeSet::new(),
        })
    }

    pub fn begin(major: u32, progress: &mut Progress, c: &mut TickContext<'_>) -> Result<Self> {
        let mut batch = Self::read(major, c.world)?;
        for (id, data) in &mut batch.components {
            if !data["pending"].is_null() {
                let to = data["pending"].take();
                let from = std::mem::replace(&mut data["state"], to);
                batch.dirty.insert(id.clone());
                emit(
                    progress,
                    c,
                    "state_changed".into(),
                    id.0.clone(),
                    Some(id.0.clone()),
                    json!({"from":from,"to":data["state"]}),
                )?;
            }
        }
        Ok(batch)
    }

    pub fn view(&self, id: &EntityId) -> Option<Value> {
        self.components
            .get(id)
            .map(|m| json!({"state":m["state"],"owned":m["owned"],"listen":m["listen"]}))
    }

    pub fn spawn(
        &mut self,
        c: &mut TickContext<'_>,
        entity: String,
        position: [f32; 3],
        state: String,
        listen: Option<String>,
    ) -> Result<()> {
        ensure!(self.enabled, "E_SDK_VERSION: spawn requires SDK 2");
        identifier(&entity)?;
        identifier(&state)?;
        if let Some(name) = &listen {
            identifier(name)?;
        }
        let id = EntityId(entity);
        ensure!(
            id.0 != "player" && !c.world.contains(&id) && self.reserved.insert(id.clone()),
            "E_SDK_DUPLICATE: {id}"
        );
        c.queue(Command::Spawn(Spawn {
            id,
            parent: None,
            transform: Transform {
                translation: position,
                ..Default::default()
            },
            components: BTreeMap::from([(
                "StateMachine".into(),
                json!({"version":1,"owned":true,"state":state,"listen":listen}),
            )]),
        }))
    }

    pub fn remove(&mut self, c: &mut TickContext<'_>, entity: String) -> Result<()> {
        let id = EntityId(entity);
        let machine = self.components.remove(&id).context("E_ENTITY_EXPIRED")?;
        let row = c.world.entity(&id)?;
        ensure!(
            machine["owned"] == true
                && id.0 != "player"
                && row.components.len() == 1
                && row.parent.is_none(),
            "E_SDK_OWNER: {id}"
        );
        self.dirty.remove(&id);
        c.queue(Command::Despawn(id))
    }

    pub fn request(&mut self, entity: String, from: String, to: String, guard: bool) -> Result<()> {
        let id = EntityId(entity);
        let data = self.components.get_mut(&id).context("E_ENTITY_EXPIRED")?;
        identifier(&from)?;
        identifier(&to)?;
        if guard && from != to && data["state"] == from && data["pending"].is_null() {
            data["pending"] = json!(to);
            self.dirty.insert(id);
        }
        Ok(())
    }

    pub fn commit(mut self, c: &mut TickContext<'_>) -> Result<()> {
        for id in self.dirty {
            let machine = self.components.remove(&id).context("E_ENTITY_EXPIRED")?;
            c.queue(Command::SetComponent(id, "StateMachine".into(), machine))?;
        }
        Ok(())
    }
}
