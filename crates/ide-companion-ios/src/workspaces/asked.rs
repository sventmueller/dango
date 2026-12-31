//! What the screens opened from the list ask it later, when it may know more than when they opened.

use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};

use ide_central::wire::EntryPlace;
use objc2_ui_kit::UINavigationController;

use super::WorkspacesController;
use crate::hub::Opens;
use crate::hub_model::place::{Leads, leads};
use crate::sessions::Servers;
use crate::settings::AccountSource;

/// The list for as long as it exists; without it no server can anything.
pub(super) struct Asked(Weak<WorkspacesController>);

impl WorkspacesController {
    pub(super) fn asked(&self) -> Asked {
        Asked(Weak::from(self))
    }

    /// What the central workspace opens its entries with.
    pub(crate) fn opens(&self) -> std::rc::Rc<dyn Opens> {
        std::rc::Rc::new(self.asked())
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

impl Opens for Asked {
    fn open(&self, place: &EntryPlace, prefix: &str, onto: &UINavigationController) -> bool {
        let Some(list) = self.0.load() else { return false };
        let source = list.ivars().shown.borrow().clone();
        match leads(place, prefix, &*source) {
            Some(Leads::Session(workspace, session)) => list.reveal_on(onto, &workspace, Some(&session.id)),
            Some(Leads::Workspace(workspace)) => list.reveal_on(onto, &workspace, None),
            Some(Leads::Card(_)) | None => return false,
        }
        true
    }

    fn settings(&self, onto: &UINavigationController) {
        if let Some(list) = self.0.load() {
            let page = crate::settings::controller(onto.mtm(), std::rc::Rc::new(list.asked()));
            onto.pushViewController_animated(&page, true);
        }
    }
}
