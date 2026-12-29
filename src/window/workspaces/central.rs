//! The central workspace among the workspaces of a window (docs/phase-43.md, E621): the pinned row above them shows it,
//! it has no folder but one fixed tab, and each window has its own, made when the user first shows it and the last of its
//! group, so the places of the projects stay theirs.

use std::rc::Rc;

use ide_ui_central::DraftCommand;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::{State, Workspace, members, show};
use crate::window::beyond::CentralList;
use crate::window::documents::ids_of;
use crate::window::folder::replace::losses_of;
use crate::window::tabs::TabWindow;
use crate::window::{AppContext, Panel, TabId, TabKind, WindowController};

/// The panels of what belongs to one project, which the central workspace is not.
const LACKING: [Panel; 4] = [Panel::Git, Panel::Tests, Panel::Debug, Panel::Ci];

impl State {
    pub(in crate::window) fn central() -> State {
        State {
            central: true,
            ..State::default()
        }
    }
}

/// The central workspace of `controller`'s window, once the user showed it there.
pub(super) fn central_of(controller: &WindowController) -> Option<Retained<WindowController>> {
    members(controller)
        .into_iter()
        .find(|member| member.workspace().is_central())
}

/// Whether the central workspace is what `controller`'s window shows.
pub(super) fn is_shown(controller: &WindowController) -> bool {
    let shown = controller.context().workspaces().of(controller.id()).selected();
    central_of(controller).is_some_and(|central| shown == Some(central.id().get()))
}

/// Shows the central workspace in `controller`'s window; nothing happens while the server has none or it is off.
pub(crate) fn show_central(controller: &WindowController) {
    let cx = controller.context();
    if !super::enabled() || cx.central().pinned().is_none() {
        return;
    }
    let central = central_of(controller).unwrap_or_else(|| {
        let central = WindowController::new_central(cx, controller.mtm());
        cx.workspaces()
            .update(controller.id(), |group| group.push(central.id().get(), None));
        crate::window::layout::restore_central(&central);
        central
    });
    show(&central);
}

/// Shows the central workspace as [`show_central`] does, ready for a message to it.
pub(crate) fn write_to_central(controller: &WindowController) {
    show_central(controller);
    let Some(central) = central_of(controller).filter(|_| is_shown(controller)) else {
        return;
    };
    // The window lays the workspace out and hands the keyboard around as it comes to the front.
    central.later(|central| {
        if let Some(page) = central.workspace().show_fixed() {
            central.context().beyond().central.write(&page);
        }
    });
}

/// Shows `list` in the central workspace of `controller`'s window, which comes to the front.
pub(crate) fn show_list(controller: &WindowController, list: CentralList) {
    show_central(controller);
    let Some(central) = central_of(controller).filter(|_| is_shown(controller)) else {
        return;
    };
    central.later(move |central| central.context().beyond().central.show_list(central, list));
}

/// Whether the draft that `controller`'s window has in front can do `command` now.
pub(crate) fn draft_can(controller: &WindowController, command: DraftCommand) -> bool {
    front_draft(controller).is_some_and(|view| ide_ui_central::can(&view, command))
}

pub(crate) fn do_with_draft(controller: &WindowController, command: DraftCommand) {
    if let Some(view) = front_draft(controller) {
        ide_ui_central::perform(&view, command);
    }
}

fn front_draft(controller: &WindowController) -> Option<Retained<NSView>> {
    let front = controller.tabs().selected()?;
    let documents = controller.tabs().documents();
    let front = documents.iter().find(|document| document.id == front)?;
    (front.kind == TabKind::Draft).then(|| front.view.clone())
}

/// Another workspace joined `controller`'s group: the central one stays behind it.
pub(super) fn keep_last(controller: &WindowController) {
    if let Some(central) = central_of(controller) {
        let id = central.id().get();
        controller.context().workspaces().update(controller.id(), |group| {
            group.move_to(id, group.len().saturating_sub(1))
        });
    }
}

/// The projects of `controller`'s group, by their windows' ids, in their order.
fn projects(controller: &WindowController) -> Vec<u64> {
    let ids = members(controller)
        .into_iter()
        .filter(|member| !member.workspace().is_central());
    ids.map(|member| member.id().get()).collect()
}

/// The project `step` places after the workspace of `controller`'s group that shows, around the end.
pub(super) fn step(controller: &WindowController, step: isize) -> Option<u64> {
    let shown = controller.context().workspaces().of(controller.id()).selected();
    stepped(&projects(controller), shown, step)
}

/// The one of `projects` that lies `step` places after `shown`; from outside of them the first, or backwards the last.
fn stepped(projects: &[u64], shown: Option<u64>, step: isize) -> Option<u64> {
    let count = projects.len().cast_signed();
    let at = projects.iter().position(|id| Some(*id) == shown);
    let next = match at {
        Some(at) => at.cast_signed() + step,
        None if step > 0 => step - 1,
        None => step,
    };
    let next = next.checked_rem_euclid(count)?;
    projects.get(next.cast_unsigned()).copied()
}

/// Whether [`step`] leads anywhere from `controller`'s window.
pub(crate) fn may_step(controller: &WindowController) -> bool {
    let least = if is_shown(controller) { 1 } else { 2 };
    projects(controller).len() >= least
}

/// `next`, which takes the place of a project that closed, or the last project of `others` where that is the central
/// workspace.
pub(super) fn rather_a_project(cx: &AppContext, next: u64, others: &[u64]) -> u64 {
    let is_central = |id: u64| {
        cx.windows()
            .get(id)
            .is_some_and(|window| window.workspace().is_central())
    };
    let project = || others.iter().rev().copied().find(|id| !is_central(*id));
    let instead = is_central(next).then(project).flatten();
    if let Some(project) = instead
        && let Some(window) = cx.windows().get(project)
    {
        cx.workspaces().update(window.id(), |group| group.select(project));
    }
    instead.unwrap_or(next)
}

/// The server's word on the central workspace changed: every window's row follows, and the central workspaces go where
/// there is no row any more.
pub(crate) fn central_changed(cx: &AppContext) {
    if cx.central().pinned().is_none() {
        withdraw(cx);
    }
    for window in cx.windows().all() {
        window.workspace().refresh_panel();
    }
}

/// Closes the central workspace of every window, which shows a project in its place, or the welcome page.
pub(super) fn withdraw(cx: &AppContext) {
    let central = cx.windows().all().into_iter();
    for central in central.filter(|window| !window.is_closed() && window.workspace().is_central()) {
        if !central.workspace().is_away() {
            match projects(&central).first().and_then(|id| cx.windows().get(*id)) {
                Some(project) => show(&project),
                None => {
                    WindowController::open(central.context(), central.mtm(), None);
                }
            }
        }
        if losses_of(&central).is_empty() {
            central.workspace().close_quietly();
        } else {
            central.workspace().close_removed();
        }
    }
}

impl Workspace<'_> {
    /// Whether this is the central workspace rather than a project's.
    pub(crate) fn is_central(&self) -> bool {
        self.state.central
    }

    /// Whether the workspace goes without `panel`.
    pub(in crate::window) fn lacks(&self, panel: Panel) -> bool {
        self.is_central() && LACKING.contains(&panel)
    }

    /// `hidden`, the panels the user hid, and those the workspace goes without.
    pub(in crate::window) fn with_lacking(&self, hidden: &[Panel]) -> Vec<Panel> {
        let lacking = LACKING.into_iter().filter(|panel| self.lacks(*panel));
        hidden.iter().copied().chain(lacking).collect()
    }

    /// Opens the tab the central workspace always has.
    pub(in crate::window) fn open_fixed(&self) {
        let page = self.controller.context().beyond().central.page(self.controller);
        self.controller.tabs().add(TabKind::Overview, None, t("Zentrale"), page);
    }

    /// Brings the tab the central workspace always has to the front, and hands out what it shows.
    pub(crate) fn show_fixed(&self) -> Option<Retained<NSView>> {
        let documents = self.controller.tabs().documents();
        let fixed = documents.iter().find(|document| self.holds_fixed(document.id))?;
        self.controller.tabs().select(fixed.id);
        Some(fixed.view.clone())
    }

    /// Whether document `id` is the one that stays as long as the window does.
    pub(in crate::window) fn holds_fixed(&self, id: TabId) -> bool {
        self.is_central()
            && self.keeps()
            && (self.controller.tabs().documents().iter())
                .any(|document| document.id == id && document.kind == TabKind::Overview)
    }

    /// Closes what stands beside the fixed document in `tab`, which stays; whether `tab` holds that document.
    pub(in crate::window) fn closes_around_fixed(&self, tab: &Rc<TabWindow>) -> bool {
        let ids = ids_of(&tab.documents());
        let (fixed, beside): (Vec<TabId>, Vec<TabId>) = ids.into_iter().partition(|id| self.holds_fixed(*id));
        if fixed.is_empty() {
            return false;
        }
        let closing = beside.clone();
        self.controller.tabs().close_together(&beside, move |controller| {
            for id in &closing {
                controller.tabs().close_now(*id);
            }
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_through_the_workspaces_passes_the_central_one() {
        assert_eq!(stepped(&[1, 2, 3], Some(3), 1), Some(1));
        assert_eq!(stepped(&[1, 2, 3], Some(1), -1), Some(3));
        assert_eq!(stepped(&[1, 2, 3], Some(9), 1), Some(1));
        assert_eq!(stepped(&[1, 2, 3], Some(9), -1), Some(3));
        assert_eq!(stepped(&[], Some(9), 1), None);
    }
}
