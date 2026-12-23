//! What the timeline and the tabs with a background task's output have their agent tab do.

use std::path::Path;
use std::sync::Arc;

use ide_session::Handle;
use ide_thread::Thread;
use ide_ui_common::workspace_host::Workspace;

use crate::AgentKey;
use crate::output_tab::TaskOwner;
use crate::tab::AgentTab;
use crate::timeline::{Timeline, TimelineOwner};

impl TimelineOwner for AgentTab {
    fn timeline(&self) -> &Timeline {
        self.conversation()
    }

    fn is_open(&self) -> bool {
        self.agents().is_some_and(|agents| agents.tab(self.key).is_some())
    }

    fn stop(&self) {
        self.stop_turn(crate::Stop::Key);
    }

    fn open_link(&self, address: &str) -> bool {
        crate::card_links::open_link(self, address)
    }

    fn came_into_view(&self) {
        self.parking.wake_deferred(self);
        self.attention.start_ticking(self);
    }
}

impl TaskOwner for AgentTab {
    fn key(&self) -> AgentKey {
        self.key
    }

    fn workspace(&self) -> Option<Workspace> {
        self.controller()
    }

    fn thread(&self) -> Arc<Thread> {
        self.view_snapshot()
    }

    fn cwd(&self) -> &Path {
        AgentTab::cwd(self)
    }

    fn session(&self) -> Option<Handle> {
        AgentTab::session(self)
    }
}

impl AgentTab {
    /// Shows the output of background task `task` in its tab, opening one if there is none; at its end either way.
    pub fn show_background_output(&self, task: &str) {
        let me: std::rc::Weak<dyn TaskOwner> = self.identity.weak();
        self.outputs.show(self, me, self.mtm, task);
    }
}
