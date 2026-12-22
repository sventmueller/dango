//! The terminals of the workspace for the screen that shows one of them, which switches between them.

use ide_companion::{Kind, Session};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::NSArray;
use objc2_ui_kit::UIViewController;

use super::SessionsController;
use super::tabs::opens_at;
use crate::compose;
use crate::live::{LiveController, Place};
use crate::tab_state;

impl SessionsController {
    /// Where the terminals of this workspace run.
    pub(super) fn place(&self) -> Place {
        let workspace = &self.ivars().workspace;
        Place {
            workspace: workspace.name.clone(),
            server: crate::direct::server_of(workspace),
            list: Weak::from(self),
        }
    }

    /// The terminals that can be shown.
    pub(crate) fn terminals(&self) -> Vec<Session> {
        let sections = self.ivars().sections.borrow();
        (sections.iter().filter(|(kind, _)| *kind == Kind::Terminal))
            .flat_map(|(_, sessions)| sessions)
            .filter(|session| opens_at(session, tab_state::of(session, self.starts())))
            .cloned()
            .collect()
    }

    /// Whether the workspace starts new work.
    pub(crate) fn starts(&self) -> bool {
        self.ivars().runs.get()
    }

    /// Shows terminal `session`, titled `title`, in place of the one that shows, if one does.
    pub(crate) fn show_terminal(&self, session: &str, title: &str, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let next = LiveController::new(self.mtm(), session, title, self.place(), self.ivars().demo);
        let mut open: Vec<Retained<UIViewController>> = navigation.viewControllers().to_vec();
        if open
            .last()
            .is_none_or(|top| top.downcast_ref::<LiveController>().is_none())
        {
            return navigation.pushViewController_animated(&next, animated);
        }
        open.pop();
        open.push(next.into_super());
        navigation.setViewControllers_animated(&NSArray::from_retained_slice(&open), false);
    }

    /// Asks on `from`, the screen in front, for a new terminal and shows it.
    pub(crate) fn new_terminal(&self, from: &UIViewController) {
        let workspace = &self.ivars().workspace;
        let remote = crate::direct::server_of(workspace);
        compose::ask_terminal(self, from, &workspace.id, remote.as_deref(), self.ivars().demo);
    }

    /// Tells the terminal that shows of a change to the list.
    pub(super) fn pass_on(&self) {
        let open = self
            .navigationController()
            .map(|navigation| navigation.viewControllers());
        for screen in open.iter().flat_map(|open| open.iter()) {
            if let Some(live) = screen.downcast_ref::<LiveController>() {
                live.offer_terminals();
            }
        }
    }
}
