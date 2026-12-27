use super::*;
use ronin_core::InputFrame;
use std::collections::VecDeque;
pub(super) struct Session {
    pub game: Game,
    pub recording: Option<ronin_replay::Replay>,
    pub revision: String,
    pub last: Instant,
    paused: bool,
    queue: VecDeque<InputFrame>,
    events: VecDeque<Value>,
    cursor: u64,
}
impl Host {
    pub(super) fn session(&mut self, name: &str, a: &Value, cancel: &AtomicBool) -> Result<Value> {
        let id = text(a, "session_id")?;
        let action = a["action"].as_str().unwrap_or("");
        if name == "ronin_session" && action == "open" {
            ensure!(self.worlds.len() < 8, "E_LIMIT: active worlds");
            ensure!(
                !self.worlds.contains_key(id),
                "E_CONFLICT: session already open"
            );
            let lock = Journal::open(&self.root)?;
            let p = ronin_project::load(&self.root)?;
            project(a, &p.id)?;
            let rev = lock.revision(&p.revision);
            revision(a, &rev)?;
            let scene = a["scene"].as_str().unwrap_or(&p.scene).to_owned();
            let seed = a["seed"].as_u64().unwrap_or(p.seed);
            let game = Game::from_project(&self.root, p, &scene, seed)?;
            check(cancel)?;
            let result =
                json!({"session_id":id,"revision":rev,"state":game.snapshot(),"seed":seed});
            self.worlds.insert(
                id.to_owned(),
                Session {
                    recording: Some(ronin_replay::Replay::new(&self.root, &game)?),
                    game,
                    last: Instant::now(),
                    revision: rev,
                    paused: false,
                    queue: VecDeque::new(),
                    events: VecDeque::new(),
                    cursor: 0,
                },
            );
            return Ok(result);
        }
        let s = self
            .worlds
            .get_mut(id)
            .context("E_SESSION: missing or expired session")?;
        project(a, &s.game.project.id)?;
        if !matches!(name, "ronin_observe" | "ronin_capture") {
            revision(a, &s.revision)?;
        }
        s.last = Instant::now();
        match name {
            "ronin_session" => match action {
                "close" => {
                    let result = json!({"session_id":id,"revision":s.revision,"closed":true});
                    self.worlds.remove(id);
                    return Ok(result);
                }
                "pause" => s.paused = true,
                "resume" => s.paused = false,
                _ => bail!("E_CONTRACT: open, pause, resume, close"),
            },
            "ronin_input" => {
                ensure!(
                    a["scenario"].is_null() != a["frames"].is_null(),
                    "E_INPUT: choose scenario or frames"
                );
                let frames = if let Some(name) = a["scenario"].as_str() {
                    ronin_testkit::load(&self.root, name)?.frames()?
                } else {
                    serde_json::from_value::<Vec<InputFrame>>(a["frames"].clone())
                        .context("E_INPUT: frames")?
                };
                ensure!(
                    !frames.is_empty() && frames.len() + s.queue.len() <= 1800,
                    "E_LIMIT: queue 1..1800"
                );
                for frame in &frames {
                    frame.validate()?;
                    ensure!(
                        frame.held.len() <= 32 && frame.held.iter().all(|key| key.len() <= 64),
                        "E_LIMIT: actions"
                    );
                }
                s.queue.extend(frames);
            }
            "ronin_step" => {
                let ticks = a["ticks"].as_u64().unwrap_or(1);
                ensure!(
                    (1..=1800).contains(&ticks) && s.game.tick() + ticks <= crate::MAX_TICKS,
                    "E_LIMIT: ticks"
                );
                ensure!(!s.paused || ticks == 1, "E_PAUSED: use one step or resume");
                for _ in 0..ticks {
                    check(cancel)?;
                    let input = s.queue.front().cloned().unwrap_or_default();
                    s.game.step(&input)?;
                    if let Some(recording) = &mut s.recording
                        && recording.push(&input, &s.game).is_err()
                    {
                        s.recording = None;
                    }
                    s.queue.pop_front();
                    if !s.game.state.events.is_empty() {
                        s.cursor += 1;
                        if s.events.len() == 4096 {
                            s.events.pop_front();
                        }
                        s.events.push_back(json!({"cursor":s.cursor,"tick":s.game.tick(),"events":s.game.state.events,"position":s.game.state.position}));
                    }
                }
            }
            "ronin_capture" => {
                let mut out = (self.capture)(&s.game, &self.root, a)?;
                out["revision"] = json!(s.revision);
                out["session_id"] = json!(id);
                return Ok(out);
            }
            "ronin_observe" => {}
            _ => bail!("E_USAGE: unknown tool"),
        }
        s.last = Instant::now();
        let after = a["cursor"].as_u64().unwrap_or_default();
        let events = s
            .events
            .iter()
            .filter(|e| e["cursor"].as_u64().unwrap() > after)
            .take(a["limit"].as_u64().unwrap_or(20) as usize)
            .collect::<Vec<_>>();
        let next = events
            .last()
            .map(|v| v["cursor"].clone())
            .unwrap_or_else(|| json!(after));
        let mut out = json!({"session_id":id,"revision":s.revision,"state":s.game.snapshot(),"paused":s.paused,
      "events":events,"cursor":next,"latest_cursor":s.cursor,"truncated_before":s.cursor-s.events.len() as u64,
      "queued":s.queue.len(),"replay_valid":s.recording.is_some()});
        if name == "ronin_observe" {
            if let Some(region) = a.get("region") {
                out["region"] = crate::observe::region(
                    &s.game,
                    serde_json::from_value(region.clone())?,
                    a["offset"].as_u64().unwrap_or(0),
                    a["limit"].as_u64().unwrap_or(20),
                )?;
                out["state"] =
                    json!({"tick":s.game.tick(),"scene":s.game.scene,"digest":s.game.sim.digest()});
            }
            if [
                "camera", "entity", "eye", "target", "width", "height", "gpu",
            ]
            .iter()
            .any(|&key| a.get(key).is_some())
            {
                let mut args = a.clone();
                args["_observe"] = json!(true);
                out["view"] = (self.capture)(&s.game, &self.root, &args)?;
            }
        }
        Ok(out)
    }
}
