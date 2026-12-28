use anyhow::{Result, ensure};
use ronin_sim::{
    Event, Phase, Simulation, TickContext, Work,
    modules::{MODULE_API_MAJOR, Module, ModuleSession, Subscriptions},
};
use std::{cell::RefCell, rc::Rc};

struct Demo {
    name: &'static str,
    closed: Rc<RefCell<Vec<&'static str>>>,
}

impl Module for Demo {
    fn api_major(&self) -> u32 {
        if self.name == "old" {
            1
        } else {
            MODULE_API_MAJOR
        }
    }

    fn initialize(
        &mut self,
        sim: &mut Simulation,
        subscriptions: &mut Subscriptions,
    ) -> Result<()> {
        subscriptions.listen(self.name)?;
        subscriptions.listen(self.name)?;
        for name in ["first", "second", "broken"] {
            sim.schedule(
                1,
                0,
                "player".into(),
                Work::External {
                    name: name.into(),
                    data: 1.into(),
                },
            )?;
        }
        ensure!(self.name != "broken", "failed after subscription");
        Ok(())
    }

    fn update(&self, phase: Phase, ctx: &mut TickContext<'_>) -> Result<()> {
        if phase == Phase::Physics {
            ctx.emit(1, "player".into(), self.name, 2.into())?;
        }
        Ok(())
    }

    fn on_event(&self, event: &Event, ctx: &mut TickContext<'_>) -> Result<()> {
        assert_eq!(event.name, self.name);
        ctx.present(0, event.entity.clone(), &event.name, event.data.clone())
    }

    fn shutdown(&mut self) {
        self.closed.borrow_mut().push(self.name);
    }
}

#[test]
fn replacement_owns_the_whole_subscription_set() -> Result<()> {
    let closed = Rc::new(RefCell::new(Vec::new()));
    let demo = |name| Demo {
        name,
        closed: closed.clone(),
    };
    let mut session = ModuleSession::start(Simulation::new(1)?, demo("first"))?;
    let before = session.simulation().digest().to_owned();
    let err = session
        .replace(Simulation::new(2)?, demo("old"))
        .unwrap_err();
    assert!(err.to_string().contains("E_MODULE_VERSION"));
    assert!(
        session
            .replace(Simulation::new(3)?, demo("broken"))
            .is_err()
    );
    assert_eq!(session.simulation().digest(), before);
    assert_eq!(*closed.borrow(), ["broken"]);
    for name in ["first", "second"] {
        if name == "second" {
            session.replace(Simulation::new(4)?, demo(name))?;
            assert_eq!(*closed.borrow(), ["broken", "first"]);
        }
        session.step(&Default::default())?;
        let events = session.simulation().presentation();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.name == name));
        assert_eq!(events[0].data, 1);
        assert_eq!(events[1].data, 2);
    }
    drop(session);
    assert_eq!(*closed.borrow(), ["broken", "first", "second"]);
    Ok(())
}
