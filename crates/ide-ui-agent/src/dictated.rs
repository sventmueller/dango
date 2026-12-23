//! The composers of the agent tabs as a dictation into them sees them.

use std::rc::{Rc, Weak};

use ide_ui_common::workspace_host::Notices;

use crate::{AgentKey, State};
use ide_ui_agent_composer::DictatedField;

/// The composer of the agent tab `key`.
pub(crate) struct TabComposer {
    tabs: Weak<State>,
    key: AgentKey,
}

impl TabComposer {
    pub(crate) fn new(tabs: &Rc<State>, key: AgentKey) -> TabComposer {
        TabComposer {
            tabs: Rc::downgrade(tabs),
            key,
        }
    }

    fn tab(&self) -> Option<Rc<crate::AgentTab>> {
        self.tabs.upgrade()?.tab(self.key)
    }
}

impl DictatedField for TabComposer {
    fn notice(&self, text: &str) -> bool {
        let controller = self.tab().and_then(|tab| tab.controller());
        controller.inspect(|controller| controller.show_notice(text)).is_some()
    }

    fn is_open(&self) -> bool {
        self.tab().is_some()
    }

    fn changed(&self) {
        if let Some(tab) = self.tab() {
            tab.refresh_send(&tab.views.composer().text());
        }
    }

    fn send(&self) {
        if let Some(tab) = self.tab() {
            crate::sending::submit_typed(&tab);
        }
    }
}
