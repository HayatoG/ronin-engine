//! Fixed-step simulation. Hooks read the committed ECS and stage commands in
//! TickContext. Only a successful tick publishes its queues, RNG and effects.
pub mod modules;
mod reference;
pub use reference::{divergence, verify_determinism};

use anyhow::{Context, Result, ensure};
use ronin_core::{
    EntityId, FixedClock, FrameAdvance, InputEdges, InputFrame, SeededRng, Tick, digest,
};
use ronin_world::{Command, Spawn, Transform, World};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

pub const HZ: u32 = 60;
pub const DT_SECONDS: f32 = 1.0 / HZ as f32;
const QUEUE_LIMIT: usize = 65_536;

/// After Commit the scheduler flushes ECS commands, validates the resulting
/// world and publishes the digest. Presentation only reads the snapshot.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Begin,
    Input,
    PrePhysics,
    Physics,
    PostPhysics,
    Animation,
    Commit,
}

pub const ORDER: [Phase; 7] = [
    Phase::Begin,
    Phase::Input,
    Phase::PrePhysics,
    Phase::Physics,
    Phase::PostPhysics,
    Phase::Animation,
    Phase::Commit,
];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Event {
    pub priority: i32,
    pub entity: EntityId,
    pub sequence: u64,
    pub name: String,
    pub data: Value,
}

impl Event {
    fn order(&self) -> (i32, &EntityId, u64) {
        (self.priority, &self.entity, self.sequence)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Work {
    Transaction { commands: Vec<Command> },
    External { name: String, data: Value },
    Timer { name: String, data: Value },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scheduled {
    tick: Tick,
    priority: i32,
    entity: EntityId,
    sequence: u64,
    work: Work,
}

impl Scheduled {
    fn order(&self) -> (Tick, i32, &EntityId, u64) {
        (self.tick, self.priority, &self.entity, self.sequence)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    seed: u64,
    rng: BTreeMap<String, SeededRng>,
    future: Arc<Vec<Scheduled>>,
    sequence: u64,
    previous_input: InputFrame,
    scripts: Value,
    physics: Value,
}

impl State {
    fn next_sequence(&mut self) -> Result<u64> {
        let next = self
            .sequence
            .checked_add(1)
            .context("E_LIMIT: effect sequence")?;
        self.sequence = next;
        Ok(next)
    }

    fn enqueue(
        &mut self,
        now: Tick,
        at: Tick,
        priority: i32,
        entity: EntityId,
        work: Work,
    ) -> Result<()> {
        ensure!(at > now, "E_TICK: enqueue only future work");
        ensure!(self.future.len() < QUEUE_LIMIT, "E_LIMIT: future queue");
        ensure!(!entity.0.trim().is_empty(), "E_ID: event entity");
        match &work {
            Work::Transaction { commands } => ensure!(
                !commands.is_empty() && commands.len() <= QUEUE_LIMIT,
                "E_LIMIT: transaction commands"
            ),
            Work::External { name, .. } | Work::Timer { name, .. } => {
                ensure!(!name.trim().is_empty(), "E_ID: event name")
            }
        }
        let item = Scheduled {
            tick: at,
            priority,
            entity,
            sequence: self.next_sequence()?,
            work,
        };
        let queue = Arc::make_mut(&mut self.future);
        let index = queue.partition_point(|other| other.order() < item.order());
        queue.insert(index, item);
        Ok(())
    }

    fn take_due(&mut self, now: Tick) -> Vec<Scheduled> {
        let end = self.future.partition_point(|item| item.tick <= now);
        if end == 0 {
            return vec![];
        }
        Arc::make_mut(&mut self.future).drain(..end).collect()
    }
}

#[derive(Default, Clone, Debug, Serialize)]
pub struct Counters {
    pub physics_steps: u64,
    pub commands: u64,
    pub transactions: u64,
    pub external_events: u64,
    pub timers: u64,
    pub pressed: u64,
    pub released: u64,
}

/// Effects emitted by one system are ordered before the following system.
/// Hooks can expose authoritative script/physics data through the corresponding
/// fields. They must keep irreversible side effects outside a pending tick.
pub struct TickContext<'a> {
    pub tick: Tick,
    pub input: &'a InputFrame,
    pub edges: &'a InputEdges,
    pub world: &'a World,
    state: &'a mut State,
    events: Vec<Event>,
    outgoing: Vec<Event>,
    commands: Vec<Command>,
}

impl TickContext<'_> {
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    pub fn scripts(&mut self) -> &mut Value {
        &mut self.state.scripts
    }
    pub fn physics(&mut self) -> &mut Value {
        &mut self.state.physics
    }

    pub fn random(&mut self, stream: &str) -> Result<u64> {
        ensure!(!stream.trim().is_empty(), "E_ID: RNG stream");
        let seed = self.state.seed;
        Ok(self
            .state
            .rng
            .entry(stream.to_string())
            .or_insert_with(|| SeededRng::new(seed, stream))
            .next_u64())
    }

    pub fn schedule(
        &mut self,
        delay: Tick,
        priority: i32,
        entity: EntityId,
        work: Work,
    ) -> Result<()> {
        let at = self
            .tick
            .checked_add(delay)
            .context("E_LIMIT: timer overflow")?;
        self.state.enqueue(self.tick, at, priority, entity, work)
    }

    fn event(
        priority: i32,
        entity: EntityId,
        name: &str,
        data: Value,
        sequence: u64,
    ) -> Result<Event> {
        ensure!(
            !entity.0.trim().is_empty() && !name.trim().is_empty(),
            "E_ID: event"
        );
        Ok(Event {
            priority,
            entity,
            sequence,
            name: name.into(),
            data,
        })
    }

    /// Contact, sensor and query events are visible to PostPhysics in stable order.
    pub fn emit(&mut self, priority: i32, entity: EntityId, name: &str, data: Value) -> Result<()> {
        ensure!(self.events.len() < QUEUE_LIMIT, "E_LIMIT: events");
        let event = Self::event(priority, entity, name, data, self.state.next_sequence()?)?;
        self.events.push(event);
        Ok(())
    }

    /// Presentation messages never control gameplay and are excluded from the digest.
    pub fn present(
        &mut self,
        priority: i32,
        entity: EntityId,
        name: &str,
        data: Value,
    ) -> Result<()> {
        ensure!(self.outgoing.len() < QUEUE_LIMIT, "E_LIMIT: presentation");
        let event = Self::event(priority, entity, name, data, self.outgoing.len() as u64)?;
        self.outgoing.push(event);
        Ok(())
    }

    pub fn queue(&mut self, command: Command) -> Result<()> {
        ensure!(self.commands.len() < QUEUE_LIMIT, "E_LIMIT: ECS commands");
        self.commands.push(command);
        Ok(())
    }

    /// See controller writes before the structural barrier. Entity creation
    /// and removal remain deferred until all phases have completed.
    pub fn transform(&self, id: &EntityId) -> Result<Transform> {
        for command in self.commands.iter().rev() {
            if let Command::SetTransform(target, t) = command
                && target == id
            {
                return Ok(*t);
            }
        }
        self.world.transform(id)
    }
}

/// Logical state for portable saves. The ECS is rebuilt by stable IDs.
/// Presentation events, profiler counters and wall-clock debt are transient.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogicalState {
    tick: Tick,
    paused: bool,
    state: State,
    digest: String,
}

impl LogicalState {
    /// Authoritative gameplay payload at the instant of the save.
    pub fn scripts(&self) -> &Value {
        &self.state.scripts
    }
}

/// Wall time for a committed simulation step. These observations never enter
/// State, Counters, the ECS, a digest or a serializable snapshot. The phase
/// timings are exclusive except that post_physics includes any script bridge.
#[derive(Debug, Default, Clone, Copy)]
pub struct StepTimings {
    pub total: Duration,
    pub scheduler: Duration,
    pub controller: Duration,
    pub physics: Duration,
    pub post_physics: Duration,
    pub animation: Duration,
    pub commit: Duration,
    pub ecs: Duration,
    pub digest: Duration,
    pub publish: Duration,
}

pub struct Simulation {
    clock: FixedClock,
    world: World,
    state: State,
    counters: Counters,
    digest: String,
    published_events: Vec<Event>,
}

// Hash the extensible payload first, before flushing ECS commands. A bad
// script state or future command cannot publish a half-committed tick.
// The ECS projection is bounded and validated by the component registry.
fn payload_digest(tick: Tick, state: &State) -> Result<String> {
    digest(&(1u32, HZ, tick, state))
}
fn state_digest(world: &World, payload: &str) -> Result<String> {
    world.digest_with(payload)
}

impl Simulation {
    pub fn new(seed: u64) -> Result<Self> {
        let mut world = World::default();
        world.queue(Command::Spawn(Spawn {
            id: EntityId::from("player"),
            parent: None,
            transform: Transform {
                translation: [0., 0., 4.],
                ..Transform::default()
            },
            components: BTreeMap::from([("Tag".into(), json!({"value":"player"}))]),
        }));
        Self::from_world(seed, world)
    }

    pub fn from_world(seed: u64, mut world: World) -> Result<Self> {
        world.flush()?;
        let state = State {
            seed,
            rng: BTreeMap::new(),
            future: Arc::default(),
            sequence: 0,
            previous_input: InputFrame::default(),
            scripts: json!({}),
            physics: json!({}),
        };
        let clock = FixedClock::default();
        let digest = state_digest(&world, &payload_digest(clock.tick(), &state)?)?;
        Ok(Self {
            world,
            clock,
            state,
            digest,
            counters: Default::default(),
            published_events: vec![],
        })
    }

    pub fn logical_state(&self) -> LogicalState {
        LogicalState {
            tick: self.tick(),
            paused: self.paused(),
            state: self.state.clone(),
            digest: self.digest.clone(),
        }
    }

    /// Restore a validated logical save. This is separate from replay seeking
    /// and makes no assertion about internal physics solver checkpoints.
    pub fn from_logical(seed: u64, world: World, logical: LogicalState) -> Result<Self> {
        let LogicalState {
            tick,
            paused,
            state,
            digest,
        } = logical;
        ensure!(
            tick < u64::MAX && state.seed == seed,
            "E_SAVE: tick or seed"
        );
        state.previous_input.validate()?;
        ensure!(
            state.future.len() <= QUEUE_LIMIT && state.sequence < u64::MAX,
            "E_SAVE: queue bounds"
        );
        ensure!(
            state
                .future
                .windows(2)
                .all(|pair| pair[0].order() < pair[1].order()),
            "E_SAVE: unordered simulation queue"
        );
        let mut seen = std::collections::BTreeSet::new();
        for item in &*state.future {
            ensure!(
                item.tick > tick
                    && item.sequence > 0
                    && item.sequence <= state.sequence
                    && seen.insert(item.sequence)
                    && !item.entity.0.trim().is_empty(),
                "E_SAVE: invalid scheduled event"
            );
            let valid = match &item.work {
                Work::Transaction { commands } => (1..=QUEUE_LIMIT).contains(&commands.len()),
                Work::External { name, .. } | Work::Timer { name, .. } => !name.trim().is_empty(),
            };
            ensure!(valid, "E_SAVE: invalid scheduled work");
        }
        let mut sim = Self::from_world(seed, world)?;
        sim.clock.step(tick)?;
        sim.set_paused(paused);
        let actual = state_digest(sim.world(), &payload_digest(tick, &state)?)?;
        ensure!(digest == actual, "E_SAVE: inconsistent logical state");
        sim.state = state;
        sim.digest = actual;
        Ok(sim)
    }

    /// Prepare a candidate at the same committed tick without sharing mutable state.
    pub fn fork(&self) -> Result<Self> {
        Ok(Self {
            world: self.world.fork()?,
            clock: self.clock,
            state: self.state.clone(),
            digest: self.digest.clone(),
            counters: self.counters.clone(),
            published_events: self.published_events.clone(),
        })
    }
    /// Keep global input edges, time and random streams across scene boundaries.
    /// Timers, physics, pending entity work and presentation belong to the old world.
    pub fn enter_scene(&self, world: World, scripts: Value) -> Result<Self> {
        let mut next = Self::from_world(self.state.seed, world)?;
        next.clock = self.clock;
        next.state.previous_input = self.state.previous_input.clone();
        next.state.rng.clone_from(&self.state.rng);
        next.state.sequence = self.state.sequence;
        next.state.scripts = scripts;
        next.digest = state_digest(&next.world, &payload_digest(next.tick(), &next.state)?)?;
        Ok(next)
    }

    pub fn pressed(&self, input: &InputFrame, action: &str) -> bool {
        input.held.contains(action) && !self.state.previous_input.held.contains(action)
    }

    /// Replace authored content between ticks. Preserve clock, RNG and future
    /// work, discard transient presentation events and seal the new snapshot.
    pub fn reconcile(&self, mut world: World, scripts: Value) -> Result<Self> {
        world.flush()?;
        let mut state = self.state.clone();
        state.scripts = scripts;
        let digest = state_digest(&world, &payload_digest(self.tick(), &state)?)?;
        Ok(Self {
            world,
            state,
            digest,
            clock: self.clock,
            counters: self.counters.clone(),
            published_events: Vec::new(),
        })
    }
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn tick(&self) -> Tick {
        self.clock.tick()
    }
    pub fn paused(&self) -> bool {
        self.clock.paused()
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.clock.set_paused(paused)
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn counters(&self) -> &Counters {
        &self.counters
    }
    pub fn presentation(&self) -> &[Event] {
        &self.published_events
    }

    /// Enqueue prepared changes and external input for an exact future tick.
    pub fn schedule(
        &mut self,
        at: Tick,
        priority: i32,
        entity: EntityId,
        work: Work,
    ) -> Result<()> {
        let mut next = self.state.clone();
        next.enqueue(self.tick(), at, priority, entity, work)?;
        self.digest = state_digest(&self.world, &payload_digest(self.tick(), &next)?)?;
        self.state = next;
        Ok(())
    }

    /// Pausing stops real-time accumulation. Explicit steps always run.
    pub fn step(&mut self, input: &InputFrame) -> Result<()> {
        self.step_with(input, reference::run)
    }

    /// The same hook receives the ordered phases exactly once each. The hook
    /// is responsible for the controller and physics in Phase::Physics.
    pub fn step_with(
        &mut self,
        input: &InputFrame,
        hook: impl FnMut(Phase, &mut TickContext<'_>) -> Result<()>,
    ) -> Result<()> {
        self.step_profiled(input, hook).map(drop)
    }

    /// Run the same fixed step, returning host-side timings on success.
    pub fn step_profiled(
        &mut self,
        input: &InputFrame,
        mut hook: impl FnMut(Phase, &mut TickContext<'_>) -> Result<()>,
    ) -> Result<StepTimings> {
        let start = Instant::now();
        let mut timing = StepTimings::default();
        input.validate()?;
        let mut clock = self.clock;
        clock.step(1)?;
        let tick = clock.tick();
        let mut state = self.state.clone();
        let mut counts = self.counters.clone();
        let mut timers = vec![];
        let mut events = vec![];
        let mut begin = vec![];
        for item in state.take_due(tick) {
            match item.work {
                Work::Transaction { commands } => {
                    ensure!(
                        commands.len() + begin.len() <= QUEUE_LIMIT,
                        "E_LIMIT: transaction batch"
                    );
                    begin.extend(commands);
                    counts.transactions += 1;
                }
                Work::External { name, data } => {
                    events.push(Event {
                        priority: item.priority,
                        entity: item.entity,
                        sequence: item.sequence,
                        name,
                        data,
                    });
                    counts.external_events += 1;
                }
                Work::Timer { name, data } => {
                    timers.push(Event {
                        priority: item.priority,
                        entity: item.entity,
                        sequence: item.sequence,
                        name,
                        data,
                    });
                    counts.timers += 1;
                }
            }
        }
        // Avoid cloning an entire ECS on ordinary steps. Transactions need an
        // isolated world because their results must be readable in Begin.
        counts.commands += begin.len() as u64;
        let mut staged = if begin.is_empty() {
            None
        } else {
            let mut copy = self.world.fork()?;
            for cmd in begin {
                copy.queue(cmd);
            }
            copy.flush()?;
            Some(copy)
        };
        let edges = input.edges(&state.previous_input);
        counts.pressed += edges.pressed.len() as u64;
        counts.released += edges.released.len() as u64;
        let mut context = TickContext {
            tick,
            input,
            edges: &edges,
            world: staged.as_ref().unwrap_or(&self.world),
            state: &mut state,
            events,
            outgoing: vec![],
            commands: vec![],
        };
        for phase in ORDER {
            if phase == Phase::PrePhysics {
                context.events.append(&mut timers);
            }
            context.events.sort_by(|a, b| a.order().cmp(&b.order()));
            let phase_start = Instant::now();
            hook(phase, &mut context)?;
            match phase {
                Phase::Begin | Phase::Input => {}
                Phase::PrePhysics => timing.controller = phase_start.elapsed(),
                Phase::Physics => timing.physics = phase_start.elapsed(),
                Phase::PostPhysics => timing.post_physics = phase_start.elapsed(),
                Phase::Animation => timing.animation = phase_start.elapsed(),
                Phase::Commit => timing.commit = phase_start.elapsed(),
            }
        }
        counts.physics_steps += 1;
        let TickContext {
            commands,
            mut outgoing,
            ..
        } = context;
        outgoing.sort_by(|a, b| a.order().cmp(&b.order()));
        state.previous_input = input.clone();
        counts.commands += commands.len() as u64;
        let hashing = Instant::now();
        let payload = payload_digest(tick, &state)?;
        let applying = Instant::now();
        let world = staged.as_mut().unwrap_or(&mut self.world);
        for command in commands {
            world.queue(command);
        }
        world.flush()?;
        let sealing = Instant::now();
        let current = state_digest(world, &payload)?;
        let publishing = Instant::now();
        if let Some(next) = staged {
            self.world = next;
        }
        self.digest = current;
        self.clock = clock;
        self.state = state;
        self.counters = counts;
        self.published_events = outgoing;
        let end = Instant::now();
        timing.total = end.duration_since(start);
        timing.ecs = sealing.duration_since(applying);
        timing.digest = applying.duration_since(hashing) + publishing.duration_since(sealing);
        timing.publish = end.duration_since(publishing);
        // Includes validation, queue processing, Begin/Input, edge detection
        // and sorting between hooks. Subtract the separately measured hooks.
        timing.scheduler = hashing.duration_since(start).saturating_sub(
            timing.controller
                + timing.physics
                + timing.post_physics
                + timing.animation
                + timing.commit,
        );
        Ok(timing)
    }

    pub fn advance(&mut self, elapsed: Duration, input: &InputFrame) -> Result<FrameAdvance> {
        self.advance_with(elapsed, input, reference::run)
    }

    pub fn advance_with(
        &mut self,
        elapsed: Duration,
        input: &InputFrame,
        mut hook: impl FnMut(Phase, &mut TickContext<'_>) -> Result<()>,
    ) -> Result<FrameAdvance> {
        input.validate()?;
        let mut clock = self.clock;
        let frame = clock.advance(elapsed)?;
        for _ in 0..frame.ticks {
            self.step_with(input, &mut hook)?;
        }
        ensure!(
            self.tick() == clock.tick(),
            "E_CLOCK: inconsistent fixed step count"
        );
        self.clock = clock;
        Ok(frame)
    }

    pub fn snapshot(&self) -> Value {
        let mut world = self.world.snapshot();
        let mut entities = serde_json::Map::new();
        if let Some(items) = world["entities"].as_array_mut() {
            for row in items {
                if let Some(id) = row["id"].as_str() {
                    entities.insert(id.to_owned(), row.take());
                }
            }
        }
        json!({"schema_version":1,"tick":self.tick(),"tick_hz":HZ,"paused":self.paused(),
            "entities":entities,"state":self.state,"counters":self.counters,
            "presentation":self.published_events,"digest":self.digest})
    }
}

#[cfg(test)]
mod tests;
