//! The agent tab in its window as the flow of its prompts reaches it (`crate::flow`).

use std::cell::RefCell;

use ide_thread::UserMessage;

use crate::flow::{Back, Shell};
use crate::model::State;
use crate::model::keeping::Kept;
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

impl Shell for AgentTab {
    fn state(&self) -> &RefCell<State> {
        &self.state
    }

    fn back(&self) -> Back<Self> {
        let back = TabRef::of(self);
        Box::new(move || back.get())
    }

    fn app_ids(&self) -> bool {
        crate::sending::app_ids(self.identity.agent())
    }

    fn save_outbox(&self) {
        self.outbox.save(self);
    }

    fn save_then(&self, done: Kept) {
        self.outbox.save_then(self, done);
    }

    fn wake(&self) {
        self.refresh_queue();
        self.parking.resume(self);
        crate::sending::send_queued(self);
    }

    fn refresh_composer(&self) {
        AgentTab::refresh_composer(self);
    }

    fn give_back(&self, message: &UserMessage) {
        crate::sending::give_back(self, message);
    }

    fn not_sent(&self, message: &UserMessage) {
        self.launcher.not_sent(self, message);
    }

    fn turn_started(&self) {
        #[cfg(feature = "checkpoints")]
        crate::checkpoint::review::turn_started(self);
    }

    fn notice(&self, text: &str) {
        if let Some(controller) = self.controller() {
            ide_ui_common::workspace_host::Notices::show_notice(&controller, text);
        }
    }

    fn show_link(&self) {
        AgentTab::show_link(self);
    }

    fn refresh(&self) {
        AgentTab::refresh(self);
    }

    fn lost(&self) {
        crate::tab_parking::lost(self);
    }

    fn send_queued(&self) {
        crate::sending::send_queued(self);
    }
}
