use super::*;

fn create(id: &str) -> Command {
    Command::Spawn(Spawn {
        id: id.into(),
        parent: None,
        components: BTreeMap::new(),
        transform: Transform::default(),
    })
}

fn timer(name: &str) -> Work {
    Work::Timer {
        name: name.to_string(),
        data: Value::Null,
    }
}

#[test]
fn r04_ten_runs_and_one_changed_frame() -> Result<()> {
    let report = verify_determinism()?;
    assert_eq!(report["runs"], 10);
    assert_eq!(report["ticks"], 3600);
    assert_eq!(report["first_divergent_tick"], 184);
    assert_eq!(report["divergence"]["entity"], "player");
    assert_ne!(
        report["divergence"]["expected"],
        report["divergence"]["actual"]
    );
    Ok(())
}

#[test]
fn barriers_sort_input_and_contacts_before_game_rules() -> Result<()> {
    let mut sim = Simulation::new(1)?;
    sim.schedule(
        1,
        0,
        "new".into(),
        Work::Transaction {
            commands: vec![create("new")],
        },
    )?;
    sim.schedule(
        1,
        2,
        "player".into(),
        Work::External {
            name: "external".into(),
            data: json!(5),
        },
    )?;
    sim.schedule(1, 1, "new".into(), timer("timer"))?;
    let mut phases = Vec::new();
    let names = |ctx: &TickContext<'_>| {
        ctx.events()
            .iter()
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    };
    sim.step_with(&InputFrame::default(), |phase, ctx| {
        phases.push(phase);
        assert!(ctx.world.contains(&"new".into()));
        match phase {
            Phase::Begin | Phase::Input => assert_eq!(names(ctx), ["external"]),
            Phase::PrePhysics => assert_eq!(names(ctx), ["timer", "external"]),
            Phase::Physics => {
                for (id, name) in [("z", "last"), ("a", "first"), ("a", "second")] {
                    ctx.emit(-1, id.into(), name, Value::Null)?;
                }
                ctx.queue(Command::SetTransform("player".into(), Transform::default()))?;
                ctx.queue(create("deferred"))?;
            }
            Phase::PostPhysics => {
                assert_eq!(names(ctx), ["first", "second", "last", "timer", "external"]);
                assert_eq!(ctx.transform(&"player".into())?.translation, [0.; 3]);
                assert_eq!(
                    ctx.world.transform(&"player".into())?.translation,
                    [0., 0., 4.]
                );
            }
            Phase::Animation | Phase::Commit => assert!(!ctx.world.contains(&"deferred".into())),
        }
        Ok(())
    })?;
    assert_eq!(phases, ORDER);
    assert!(sim.world().contains(&"deferred".into()));
    let counts = sim.counters();
    assert_eq!(
        [
            counts.physics_steps,
            counts.external_events,
            counts.timers,
            counts.transactions
        ],
        [1; 4]
    );
    assert_eq!(counts.commands, 3);
    Ok(())
}

#[test]
fn failed_tick_keeps_transactions_rng_and_effects_pending() -> Result<()> {
    let mut sim = Simulation::new(3)?;
    sim.schedule(
        1,
        0,
        "new".into(),
        Work::Transaction {
            commands: vec![create("new")],
        },
    )?;
    let original = sim.snapshot();
    for failure in 0..3 {
        let result = sim.step_with(&InputFrame::default(), |phase, ctx| {
            if phase == Phase::Input {
                ctx.random("interaction")?;
                ctx.schedule(1, 0, "new".into(), timer("timer"))?;
                ctx.present(0, "new".into(), "sound", Value::Null)?;
                ctx.queue(create("other"))?;
                match failure {
                    0 => anyhow::bail!("injected failure"),
                    1 => ctx.queue(Command::Despawn("absent".into()))?,
                    _ => *ctx.scripts() = (0..129).fold(Value::Null, |v, _| Value::Array(vec![v])),
                }
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(sim.snapshot(), original);
    }
    sim.step(&InputFrame::default())?;
    assert_eq!(sim.tick(), 1);
    assert!(sim.world().contains(&"new".into()));
    assert!(!sim.world().contains(&"other".into()));
    Ok(())
}

#[test]
fn state_and_future_work_affect_digest_while_presentation_does_not() -> Result<()> {
    let mut empty = Simulation::new(4)?;
    empty.step(&InputFrame::default())?;
    let mut rendered = Simulation::new(4)?;
    rendered.step_with(&InputFrame::default(), |phase, ctx| {
        if phase == Phase::Commit {
            ctx.present(2, "player".into(), "second", json!(11))?;
            ctx.present(1, "player".into(), "first", json!(1))?;
            ctx.queue(Command::SetComponent(
                "player".into(),
                "Camera".into(),
                json!({}),
            ))?;
        }
        Ok(())
    })?;
    assert_eq!(rendered.digest(), empty.digest());
    assert_eq!(rendered.presentation()[0].name, "first");
    assert!(divergence(&rendered, &empty).is_none());
    for field in ["rng", "future", "scripts", "physics"] {
        let mut candidate = Simulation::new(4)?;
        candidate.step_with(&InputFrame::default(), |phase, ctx| {
            if phase == Phase::Animation {
                match field {
                    "rng" => {
                        let mut independent = SeededRng::new(4, "a");
                        assert_eq!(ctx.random("a")?, independent.next_u64());
                        ctx.random("b")?;
                        assert_eq!(ctx.random("a")?, independent.next_u64());
                    }
                    "future" => ctx.schedule(7, 0, "player".into(), timer("delayed"))?,
                    "scripts" => ctx.scripts()["score"] = json!(1),
                    "physics" => ctx.physics()["speed"] = json!(2),
                    _ => unreachable!(),
                }
            }
            Ok(())
        })?;
        let diff = divergence(&empty, &candidate).expect("authoritative change");
        assert!(
            diff["path"]
                .as_str()
                .unwrap()
                .starts_with(&format!("/state/{field}"))
        );
    }
    Ok(())
}

#[test]
fn pause_catch_up_and_manual_ticks_follow_the_same_input_edges() -> Result<()> {
    let mut sim = Simulation::new(5)?;
    let mut manual = Simulation::new(5)?;
    let mut frame = InputFrame {
        movement: [0., 1.],
        held: ["interact".into()].into(),
        ..Default::default()
    };
    sim.set_paused(true);
    assert_eq!(sim.advance(Duration::from_secs(1), &frame)?.ticks, 0);
    sim.step(&frame)?;
    assert_eq!(sim.tick(), 1);
    sim.set_paused(false);
    let first = sim.advance(Duration::from_secs(1), &frame)?;
    assert_eq!((first.ticks, first.lag_ticks), (8, 52));
    while sim.tick() < 61 {
        sim.advance(Duration::ZERO, &frame)?;
    }
    for _ in 0..61 {
        manual.step(&frame)?;
    }
    frame.held.clear();
    manual.step(&frame)?;
    sim.step(&frame)?;
    assert_eq!(sim.digest(), manual.digest());
    assert_eq!(sim.counters().pressed, 1);
    assert_eq!(sim.counters().released, 1);
    assert_eq!(sim.counters().timers, 1);
    let snapshot = sim.snapshot();
    assert_eq!(snapshot["state"]["scripts"]["ready_at"], 7);
    let z = snapshot["entities"]["player"]["transform"]["translation"][2]
        .as_f64()
        .unwrap();
    assert!((z - 0.9).abs() < 1e-5);
    Ok(())
}

#[test]
fn invalid_input_or_future_transform_does_not_change_digest() -> Result<()> {
    let mut sim = Simulation::new(6)?;
    let before = sim.snapshot();
    let bad = InputFrame {
        movement: [f32::NAN, 0.],
        ..Default::default()
    };
    assert!(sim.step(&bad).is_err());
    assert!(sim.advance(Duration::from_secs(1), &bad).is_err());
    assert!(sim.schedule(0, 0, "player".into(), timer("now")).is_err());
    let trs = Transform {
        translation: [f32::INFINITY, 0., 0.],
        ..Default::default()
    };
    let work = Work::Transaction {
        commands: vec![Command::SetTransform("player".into(), trs)],
    };
    assert!(sim.schedule(3, 0, "player".into(), work).is_err());
    assert_eq!(sim.snapshot(), before);
    Ok(())
}

#[test]
fn host_elapsed_time_does_not_enter_simulation_state() -> Result<()> {
    let mut plain = Simulation::new(721)?;
    let mut profiled = plain.fork()?;
    let input = InputFrame {
        movement: [0.25, 0.5],
        ..Default::default()
    };
    plain.step(&input)?;
    let t = profiled.step_profiled(&input, |phase, ctx| {
        if phase == Phase::Physics {
            std::thread::sleep(Duration::from_millis(1));
        }
        reference::run(phase, ctx)
    })?;
    assert!(!t.physics.is_zero());
    assert_eq!(
        t.total,
        t.scheduler
            + t.controller
            + t.physics
            + t.post_physics
            + t.animation
            + t.commit
            + t.ecs
            + t.digest
            + t.publish
    );
    assert_eq!(plain.digest(), profiled.digest());
    assert_eq!(plain.snapshot(), profiled.snapshot());
    assert_eq!(
        serde_json::to_value(plain.logical_state())?,
        serde_json::to_value(profiled.logical_state())?
    );
    Ok(())
}
