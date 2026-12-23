//! A tab out of view on a session its server released while idle (E453): it shows the conversation as the registry
//! reads it there and leaves the session asleep until the tab comes to the front, gets a prompt, or something else
//! woke it, when it joins the same session (R165).

use std::rc::Rc;
use std::sync::Arc;

use ide_session::SessionId;
use ide_thread::{Change, Lane};
use ide_ui_common::util::main_soon;

use crate::parts::parking::Parking;
use crate::tab::AgentTab;
use crate::{Rested, Sessions, Sleeper};

impl Parking {
    /// Has `tab`, which opens again on the session `resume`, rest on it where the registry keeps it asleep; whether it
    /// does. One that is in front by the next turn of the main loop starts then.
    pub(super) fn rest(&self, tab: &AgentTab, sessions: &dyn Sessions, resume: &str) -> bool {
        let refused =
            (tab.controller()).is_some_and(|controller| crate::tab_trust::refused(tab, &controller).is_some());
        if tab.is_driven() || refused || tab.state.borrow().holds_prompts() {
            return false;
        }
        let Some(sleeper) = sessions.rest(tab.cwd(), resume) else {
            return false;
        };
        self.fall_asleep(tab, sleeper);
        main_soon(self.callback(tab, |tab| tab.parking.wake_deferred(tab)));
        true
    }

    fn fall_asleep(&self, tab: &AgentTab, sleeper: Sleeper) {
        self.deferred.set(true);
        *self.asleep.borrow_mut() = Some(sleeper);
        tab.refresh();
    }

    fn rests_on(&self, sleeper: &Sleeper) -> bool {
        self.asleep.borrow().as_ref() == Some(sleeper)
    }

    /// The tab closes: the session it rests on ends as one it runs does.
    pub(crate) fn close(&self, tab: &AgentTab) {
        let asleep = self.asleep.borrow_mut().take();
        if let (Some(sleeper), Some(sessions)) = (asleep, tab.launcher.sessions()) {
            sessions.end_resting(&sleeper);
        }
    }

    /// The prompts the tab kept over the app's restart are back: a tab resting on its session starts for them.
    pub(crate) fn prompts_restored(&self, tab: &AgentTab) {
        if self.asleep.borrow().is_some() && tab.state.borrow().holds_prompts() {
            tab.launcher.start(tab);
        }
    }
}

/// Whether a tab on `session` needs it now, so that it is joined again even where its server released it: the user
/// looks at the tab, a prompt waits or is on its way, or the tab did not start the session.
pub fn session_needed(state: &crate::State, session: SessionId) -> bool {
    tabs_on(state, session).iter().any(|tab| {
        let tab_state = tab.state.borrow();
        tab.is_driven()
            || tab.is_shown()
            || tab.overlays.current().is_some()
            || tab_state.holds_prompts()
            || tab_state.fork().is_some()
            || tab_state.remote() == Some(true)
    })
}

/// Whether a tab on `session` is on screen.
pub fn session_shown(state: &crate::State, session: SessionId) -> bool {
    tabs_on(state, session).iter().any(|tab| tab.is_shown())
}

/// The server keeps `session` asleep as `sleeper`: the tabs on it rest on it from now on.
pub fn session_rests(state: &crate::State, session: SessionId, sleeper: &Sleeper) {
    for tab in tabs_on(state, session) {
        tab.persist();
        // Ending the source would end the session, which the registry let go already.
        let _asleep = tab.state.borrow_mut().end();
        tab.parking.fall_asleep(&tab, sleeper.clone());
    }
}

/// Tells the tabs resting on `sleeper` what became of it.
pub fn session_rested(state: &crate::State, sleeper: &Sleeper, now: &Rested) {
    let resting = (state.tabs().into_iter()).filter(|tab| tab.parking.rests_on(sleeper));
    for tab in resting {
        match now {
            Rested::Sleeps(thread) => tab.absorb(Arc::clone(thread), &[Change::Cleared]),
            Rested::Woke => tab.launcher.start(&tab),
            Rested::Gone => {
                tab.parking.asleep.take();
                if tab.state.borrow().thread().entries(&Lane::Main).is_empty() {
                    tab.parking.open_parked(&tab);
                }
            }
        }
    }
}

/// The session of the server's tab `tab` shows sleeps there: a tab that waits to start shows its conversation as the
/// server has it meanwhile, without waking it.
pub fn server_tab_rests(tab: &AgentTab) {
    if !tab.parking.deferred.get() || tab.parking.asleep.borrow().is_some() {
        return;
    }
    let (sessions, resume) = (tab.launcher.sessions(), tab.session_id());
    let rests = match (sessions, &resume) {
        (Some(sessions), Some(resume)) => tab.parking.rest(tab, &**sessions, resume),
        _ => false,
    };
    if !rests {
        super::server_tab_runs(tab);
    }
}

fn tabs_on(state: &crate::State, session: SessionId) -> Vec<Rc<AgentTab>> {
    (state.tabs().into_iter())
        .filter(|tab| crate::feed::fed_session(tab) == Some(session))
        .collect()
}
