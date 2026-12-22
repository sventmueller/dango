//! What the agent tabs hold, for the app's account of its memory, and what a tab out of view gives up under memory
//! pressure (E315): the cards of its timeline, which it builds again for the rows in view once it shows. The
//! conversation, the composer's text and the queued prompts stay.

use ide_core::memory::held::{Kind, Part, json_bytes};

use crate::{AgentKey, State};

/// The parts every open agent tab holds: its timeline's entries and layout, and the prompts waiting for their turn.
pub fn held(state: &State) -> Vec<Part> {
    let mut parts = Vec::new();
    for tab in state.tabs() {
        tab.conversation().held(&mut parts);
        let queue = tab.state.borrow().queue().to_vec();
        if !queue.is_empty() {
            parts.push(Part::later(Kind::Waiting, move || json_bytes(&queue)));
        }
    }
    parts
}

/// Every open agent tab with whether some of its timeline shows on a screen.
pub fn seen(state: &State) -> Vec<(AgentKey, bool)> {
    state
        .tabs()
        .iter()
        .map(|tab| (tab.key, tab.conversation().seen()))
        .collect()
}

/// Lets the timeline of tab `key` go of its cards if it is out of view.
pub fn relieve(state: &State, key: AgentKey) {
    if let Some(tab) = state.tab(key) {
        tab.conversation().relieve();
    }
}
