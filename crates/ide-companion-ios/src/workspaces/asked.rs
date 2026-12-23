//! What the screens opened from the list ask it later, when it may know more than when they opened.

use objc2::rc::Weak;

use super::WorkspacesController;
use crate::sessions::Servers;
use crate::settings::AccountSource;

/// The list for as long as it exists; without it no server can anything.
pub(super) struct Asked(Weak<WorkspacesController>);

impl WorkspacesController {
    pub(super) fn asked(&self) -> Asked {
        Asked(Weak::from(self))
    }
}

impl Servers for Asked {
    fn can_trust(&self, workspace: &str) -> bool {
        self.0.load().is_some_and(|list| list.can_trust(workspace))
    }

    fn server_can(&self, workspace: &str, what: &str) -> bool {
        self.0.load().is_some_and(|list| list.server_can(workspace, what))
    }
}

impl AccountSource for Asked {
    fn offered_accounts(&self) -> Vec<(String, ide_companion::Accounts)> {
        self.0.load().map(|list| list.offered_accounts()).unwrap_or_default()
    }

    fn demo(&self) -> bool {
        self.0.load().is_some_and(|list| list.demo())
    }
}
