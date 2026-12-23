//! The registry the agent tabs run their sessions in where the app hands over none: one per app, its processes under
//! the app's supervisor.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ide_process::Supervisor;
use ide_session::{Command, Driver, Launch, LaunchError, Registry, Reply, SessionId, UserRule};

/// The app's registry as the agent tabs reach it.
pub(crate) struct Local {
    registry: RefCell<Registry>,
}

impl Local {
    /// An empty registry whose sessions start under the app's supervisor and which `wake` hears of once a session
    /// reported something, on any thread.
    pub(crate) fn new(wake: impl Fn(SessionId) + Send + Sync + 'static) -> Rc<Local> {
        Rc::new(Local {
            registry: RefCell::new(Registry::new(Supervisor::global().clone(), Arc::new(wake))),
        })
    }

    /// Hands the feeds of `session` what it reported.
    pub(crate) fn flush(&self, session: SessionId) {
        let fed = self.registry.borrow_mut().flush(session);
        drop(fed);
    }

    /// Stops every session, as the app quits.
    pub(crate) fn stop_all(&self) {
        self.registry.borrow_mut().stop_all();
    }
}

impl crate::Sessions for Local {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        let mut registry = self.registry.borrow_mut();
        registry.get_mut(session).map(|driver| driver.apply(command))
    }

    fn with_local_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool {
        let mut registry = self.registry.borrow_mut();
        match registry.get_mut(session) {
            Some(driver) => {
                f(driver);
                true
            }
            None => false,
        }
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        self.registry.borrow_mut().start(launch, Box::new(UserRule))
    }

    fn end(&self, session: SessionId) {
        let removed = self.registry.borrow_mut().remove(session);
        drop(removed);
    }
}

#[cfg(test)]
mod tests {
    use ide_session::{AgentPath, Script, UserChoices};

    use super::*;
    use crate::Sessions;

    fn scripted() -> Launch {
        Launch::new(
            AgentPath::Scripted(Script::new(Vec::new())),
            std::env::temp_dir(),
            Vec::new(),
            UserChoices::default(),
        )
    }

    #[test]
    fn a_session_runs_in_the_registry_until_it_ends() {
        let local = Local::new(|_| {});
        let session = local.start(scripted()).expect("the scripted session");
        let mut reached = false;
        assert!(local.with_local_driver(session, &mut |_| reached = true));
        assert!(reached, "the driver of a running session is at hand");
        assert!(matches!(local.command(session, Command::State), Some(Reply::State(_))));
        local.end(session);
        assert!(
            !local.with_local_driver(session, &mut |_| panic!("the session ended")),
            "an ended session has no driver"
        );
        assert!(
            local.command(session, Command::State).is_none(),
            "an ended session answers nothing"
        );
    }

    #[test]
    fn quitting_stops_every_session_and_leaves_the_tabs_theirs() {
        let local = Local::new(|_| {});
        let first = local.start(scripted()).expect("the scripted session");
        let second = local.start(scripted()).expect("the scripted session");
        assert_ne!(first, second);
        local.stop_all();
        assert!(
            local.registry.borrow().get(first).is_some(),
            "stopping leaves the tabs their sessions"
        );
    }
}
