//! Opens the screen of one of the workspace's terminals.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::NSArray;
use objc2_ui_kit::UIViewController;

use super::SessionsController;
use crate::live::{LiveController, Place};

impl SessionsController {
    /// Where the terminals of this workspace run.
    pub(super) fn place(&self) -> Place {
        let workspace = &self.ivars().workspace;
        Place {
            workspace: workspace.name.clone(),
            server: crate::direct::server_of(workspace),
        }
    }

    /// Shows terminal `session`, titled `title`, in place of the one that shows, if one does.
    pub(crate) fn show_terminal(&self, session: &str, title: &str, animated: bool) {
        let Some(navigation) = self.navigationController() else {
            return;
        };
        let next = LiveController::new(self.mtm(), session, title, self.place(), self.ivars().demo);
        next.runs(self.command_in(session));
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

    fn command_in(&self, session: &str) -> Option<String> {
        let listed = self.ivars().listed.borrow();
        let session = listed.iter().find(|listed| listed.id == session)?;
        session.running_command().map(str::to_owned)
    }

    /// Tells the terminal that shows which command the list names for it now.
    pub(super) fn name_command(&self) {
        let open = self
            .navigationController()
            .map(|navigation| navigation.viewControllers());
        for screen in open.iter().flat_map(|open| open.iter()) {
            if let Some(live) = screen.downcast_ref::<LiveController>() {
                live.runs(self.command_in(live.session()));
            }
        }
    }
}
