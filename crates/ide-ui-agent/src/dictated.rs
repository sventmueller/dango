//! The composers as a dictation into them sees them.

use std::rc::{Rc, Weak};

use ide_ui_common::workspace_host::{Notices, Workspace, WorkspaceId};

use crate::host::DictatedField;
use crate::{AgentKey, State};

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
            tab.refresh_send(&tab.composer.text());
        }
    }

    fn send(&self) {
        if let Some(tab) = self.tab() {
            tab.submit_typed();
        }
    }
}

/// A composer outside the agent tabs, in the workspace if it has one.
pub(crate) struct PlainField(pub(crate) Option<WorkspaceId>);

impl DictatedField for PlainField {
    fn notice(&self, text: &str) -> bool {
        (self.0.and_then(Workspace::open))
            .inspect(|workspace| workspace.show_notice(text))
            .is_some()
    }
}
