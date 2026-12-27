//! The threads agents opened for others (E581): who still works among them, and stopping them all at once.

use std::rc::Rc;

use splat_i18n::tf;

use crate::panel::AgentPanel;
use crate::{AgentStatus, AgentTab, State, Stop, holds_prompts};

/// The open tabs an agent opened whose own agent works or waits for the user.
pub fn led_working(state: &State) -> Vec<Rc<AgentTab>> {
    let host = crate::host::host();
    let tabs = state.agent_tabs.tabs.borrow().clone();
    (tabs.into_iter())
        .filter(|tab| {
            let works = matches!(tab.agent_status(), AgentStatus::Running | AgentStatus::Waiting);
            (works || holds_prompts(tab)) && host.is_led(tab.thread_id())
        })
        .collect()
}

/// Stops them all.
pub(crate) fn stop_all(state: &State) {
    for tab in led_working(state) {
        tab.stop_turn(Stop::Button);
    }
}

impl AgentPanel {
    /// Shows how many of them work, with the button that stops them, or nothing while none does.
    pub(crate) fn show_led(&self, state: &State) {
        let working = led_working(state).len();
        self.agents.show_led(match working {
            0 => None,
            _ => Some(tf("Von Agenten gestartet: {}", &[&working.to_string()])),
        });
    }
}
