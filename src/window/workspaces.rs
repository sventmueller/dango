//! Workspaces (E202): folder windows that share one place on screen, of which one shows, listed in the sidebar's
//! workspaces panel. Each is a window controller of its own with its tab group; a switch brings one group back at the
//! place of the one that shows and takes that one off screen, as Tapa does, so what runs in either keeps running.
//! While the workspaces symbol is hidden, the windows are on their own as before.

mod closing;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod swap;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use ide_core::workspaces::Group;
use ide_ui_common::workspace_host::WindowId;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use splat_i18n::t;

use super::{Panel, WindowController, activity_bar};
use crate::context::AppContext;
pub(crate) use closing::{closes_app_instead, closes_group_instead, quit};
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::title_bars;
pub(in crate::window) use swap::Away;

/// The groups of windows that share a place, each of more than one window; a window in none is on its own.
#[derive(Default)]
pub(crate) struct Groups {
    groups: RefCell<Vec<Group>>,
    /// What the agent tabs' notifications said.
    #[cfg(feature = "selftest")]
    notices: RefCell<Vec<ide_ui_common::notify::Message>>,
}

impl Groups {
    /// The group of window `id`, else one of it alone.
    pub(crate) fn of(&self, id: WindowId) -> Group {
        self.groups
            .borrow()
            .iter()
            .find(|group| group.contains(id.get()))
            .cloned()
            .unwrap_or_else(|| Group::of(id.get()))
    }

    /// Every group of more than one window.
    pub(crate) fn all(&self) -> Vec<Group> {
        self.groups.borrow().clone()
    }

    /// Changes the group of window `id`, one of it alone if it has none; a group left with one window or none ends.
    fn update<R>(&self, id: WindowId, change: impl FnOnce(&mut Group) -> R) -> R {
        let mut groups = self.groups.borrow_mut();
        let index = match groups.iter().position(|group| group.contains(id.get())) {
            Some(index) => index,
            None => {
                groups.push(Group::of(id.get()));
                groups.len() - 1
            }
        };
        let answer = change(&mut groups[index]);
        groups.retain(|group| group.len() > 1);
        answer
    }

    /// Puts the groups back as a launch found them.
    fn set(&self, groups: Vec<Group>) {
        *self.groups.borrow_mut() = groups.into_iter().filter(|group| group.len() > 1).collect();
    }

    fn clear(&self) -> Vec<Group> {
        std::mem::take(&mut *self.groups.borrow_mut())
    }
}

/// A window's part in its group: what it kept while off screen, and what waits for it to show.
#[derive(Default)]
pub(in crate::window) struct State {
    pub(in crate::window) away: RefCell<Option<Away>>,
    /// The workspace that shows once full screen has ended, which a switch in full screen waits for.
    after_full_screen: Cell<Option<WindowId>>,
    /// Whether the window's close button was clicked, so its last tab closes the window.
    pub(in crate::window) closing_window: Cell<bool>,
    /// Whether a close of the whole group was asked for and not answered yet.
    group_close_asked: Cell<bool>,
    /// The state its documents last reported, so that the workspaces panel follows only a change: none, working,
    /// or waiting for the user.
    status: Cell<Status>,
    panel: RefCell<Option<Retained<crate::workspaces_panel::WorkspacesPanel>>>,
}

/// What a workspace's documents report, as its row shows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Quiet,
    Working,
    Waiting,
}

/// How long after full screen began a switch that waited for it asks to leave it again.
const FULL_SCREEN_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// Whether workspaces are on: their symbol shows in the activity bar.
pub(crate) fn enabled() -> bool {
    !activity_bar::hidden().contains(&Panel::Workspaces)
}

/// The windows of `controller`'s group, in its order.
pub(crate) fn members(controller: &WindowController) -> Vec<Retained<WindowController>> {
    let cx = controller.context();
    cx.workspaces()
        .of(controller.id())
        .ids()
        .into_iter()
        .filter_map(|id| cx.windows().get(id))
        .filter(|member| !member.is_closed())
        .collect()
}

/// Shows workspace `target`: a window that shows comes to the front; else its windows come back at the place of the
/// workspace of its group that shows, which leaves the screen. In full screen that one leaves full screen first and
/// the target takes it.
pub(crate) fn show(target: &WindowController) {
    let cx = target.context();
    let group = cx.workspaces().of(target.id());
    let shown = group
        .selected()
        .filter(|id| *id != target.id().get())
        .and_then(|id| cx.windows().get(id))
        .filter(|member| !member.is_away() && !member.is_closed());
    cx.workspaces()
        .update(target.id(), |group| group.select(target.id().get()));
    match shown {
        Some(shown) if !target.is_on_screen() => {
            if shown.in_full_screen() {
                shown.ivars().workspace.after_full_screen.set(Some(target.id()));
                if let Some(window) = shown.window() {
                    window.toggleFullScreen(None);
                }
                return;
            }
            swap::swap(&shown, target);
        }
        _ => {
            if target.is_away() {
                let place = target.window().map(|window| window.frame());
                if let Some(place) = place {
                    target.come_back_at(place, None, None);
                }
            } else if let Some(window) = target.window() {
                window.makeKeyAndOrderFront(None);
            }
        }
    }
    refresh(target);
    crate::session::changed();
}

/// Shows the workspace `step` places after the one of `controller`'s group that shows, around the end.
pub(crate) fn step(controller: &WindowController, step: isize) {
    let cx = controller.context();
    let next = cx.workspaces().of(controller.id()).step(step);
    if let Some(next) = next.filter(|id| *id != controller.id().get())
        && let Some(target) = cx.windows().get(next)
    {
        show(&target);
    }
}

/// Opens `folder` as a workspace of `front`'s group, after the one that shows, and shows it with its tabs; a window
/// that shows `folder` already comes forward instead.
pub(crate) fn join(front: &WindowController, folder: PathBuf) -> Retained<WindowController> {
    let cx = Rc::clone(front.context());
    if let Some(open) = cx.windows().find(|w| w.project().as_deref() == Some(&*folder)) {
        open.bring_to_front();
        return open;
    }
    let controller = WindowController::new(&cx, front.mtm(), Some(folder));
    super::agent_choices::refresh(&cx);
    cx.workspaces()
        .update(front.id(), |group| group.add(controller.id().get(), None));
    show(&controller);
    controller.restore_layout();
    crate::session::changed();
    controller
}

/// Lets the user pick a folder and opens it as a workspace of `controller`'s group.
pub(crate) fn ask_for_folder(controller: &WindowController) {
    if let Some(folder) = crate::workspaces_panel::choose_folder(controller.mtm()) {
        crate::app::open_project_from(
            controller.context(),
            controller.mtm(),
            folder,
            Some(objc2::Message::retain(controller)),
        );
    }
}

/// A window a launch put back as a workspace of a group.
pub(crate) struct Restored {
    /// The group's place among the groups of the last run.
    pub(crate) group: usize,
    /// Whether it was the workspace that showed.
    pub(crate) shown: bool,
    pub(crate) name: Option<String>,
    pub(crate) controller: Retained<WindowController>,
}

/// Puts the groups of the last run back from `restored`, in their order: the workspace that showed stays, the others
/// go off screen; a group whose workspace that showed did not come back shows its first.
pub(crate) fn put_back(cx: &AppContext, restored: Vec<Restored>) {
    let mut indices: Vec<usize> = restored.iter().map(|member| member.group).collect();
    indices.dedup();
    let mut groups = Vec::new();
    let mut fronts = Vec::new();
    for index in indices {
        let members: Vec<&Restored> = restored.iter().filter(|member| member.group == index).collect();
        let mut group = Group::default();
        for member in &members {
            group.push(member.controller.id().get(), member.name.clone());
        }
        let front = members
            .iter()
            .find(|member| member.shown && member.controller.is_on_screen())
            .or_else(|| members.first());
        for member in &members {
            let is_front = front.is_some_and(|front| front.controller.id() == member.controller.id());
            if !is_front || !member.controller.is_on_screen() {
                member.controller.take_away();
            }
        }
        if let Some(front) = front {
            group.select(front.controller.id().get());
            fronts.push(front.controller.clone());
        }
        groups.push(group);
    }
    cx.workspaces().set(groups);
    for front in fronts {
        if !front.is_on_screen() {
            show(&front);
        }
        refresh(&front);
    }
}

/// Gives workspace `id` the name `name`; an empty one goes back to the folder's.
pub(crate) fn rename(controller: &WindowController, name: &str) {
    controller
        .context()
        .workspaces()
        .update(controller.id(), |group| group.rename(controller.id().get(), name));
    refresh(controller);
    crate::session::changed();
}

/// Moves `controller`'s workspace to `index` among its group's.
pub(crate) fn move_to(controller: &WindowController, index: usize) {
    controller
        .context()
        .workspaces()
        .update(controller.id(), |group| group.move_to(controller.id().get(), index));
    refresh(controller);
    crate::session::changed();
}

/// The name the user gave `controller`'s workspace.
pub(crate) fn name_of(controller: &WindowController) -> Option<String> {
    controller
        .context()
        .workspaces()
        .of(controller.id())
        .name(controller.id().get())
        .map(str::to_string)
}

/// The name `controller`'s workspace shows: the user's, else its folder's.
pub(crate) fn title_of(controller: &WindowController) -> String {
    ide_core::workspaces::title(
        name_of(controller).as_deref(),
        controller.project().as_deref(),
        t("Ohne Ordner"),
    )
}

/// Turns workspaces on or off for every window and the next start: off, each group's windows come apart into
/// windows of their own beside the one that showed, and nothing closes.
pub(crate) fn set_enabled(cx: &AppContext, on: bool) {
    let mut hidden = activity_bar::hidden();
    hidden.retain(|panel| *panel != Panel::Workspaces);
    if !on {
        hidden.push(Panel::Workspaces);
    }
    activity_bar::store_hidden(&hidden);
    symbols_changed(cx);
}

/// The hidden symbols changed, here or on another Mac: every window's activity bar follows, and the groups come apart
/// when workspaces went off.
pub(crate) fn symbols_changed(cx: &AppContext) {
    let hidden = activity_bar::hidden();
    for window in cx.windows().all() {
        window.leave_out_symbols(&hidden);
    }
    if hidden.contains(&Panel::Workspaces) {
        closing::come_apart(cx);
    }
}

/// Lists the group of `controller` anew in the workspaces panel of each of its windows, and names them anew.
pub(crate) fn refresh(controller: &WindowController) {
    for member in members(controller) {
        member.update_title();
        member.refresh_workspaces_panel();
    }
}

impl WindowController {
    /// Whether the window is off screen as a workspace that does not show.
    pub(crate) fn is_away(&self) -> bool {
        self.ivars().workspace.away.borrow().is_some()
    }

    /// Whether the window of the tab in front is on screen.
    fn is_on_screen(&self) -> bool {
        !self.is_away() && self.window().is_some_and(|window| window.isVisible())
    }

    pub(in crate::window) fn in_full_screen(&self) -> bool {
        self.window().is_some_and(|window| {
            window
                .styleMask()
                .contains(objc2_app_kit::NSWindowStyleMask::FullScreen)
        })
    }

    /// Full screen began: a switch asked for while it was still coming, which AppKit let pass, leaves it now.
    pub(in crate::window) fn full_screen_entered(&self) {
        if self.ivars().workspace.after_full_screen.get().is_none() {
            return;
        }
        // AppKit lets a request to leave pass also while it tells that full screen began; a moment later it takes it.
        let id = self.id();
        crate::util::main_after(FULL_SCREEN_SETTLE, move || {
            super::deliver(id, |controller| {
                if controller.ivars().workspace.after_full_screen.get().is_some()
                    && controller.in_full_screen()
                    && let Some(window) = controller.window()
                {
                    window.toggleFullScreen(None);
                }
            });
        });
    }

    /// Full screen ended: a workspace that waited for it shows now, and takes full screen.
    pub(in crate::window) fn full_screen_ended(&self) {
        let Some(id) = self.ivars().workspace.after_full_screen.take() else {
            return;
        };
        let Some(target) = self.context().windows().get(id.get()) else {
            return;
        };
        swap::swap(self, &target);
        refresh(&target);
        super::deliver(target.id(), |target| {
            if let Some(window) = target.window() {
                window.toggleFullScreen(None);
            }
        });
    }

    /// What the documents of the window report, the most pressing first.
    pub(crate) fn workspace_status(&self) -> Status {
        let mut status = Status::Quiet;
        for document in self.documents() {
            match document.status_colour() {
                Some(colour) if *colour == *objc2_app_kit::NSColor::systemRedColor() => return Status::Waiting,
                Some(_) => status = Status::Working,
                None => {}
            }
        }
        status
    }

    /// A document's dot changed: the workspaces panels of the group follow when the workspace's state did.
    pub(in crate::window) fn status_may_have_changed(&self) {
        let status = self.workspace_status();
        if self.ivars().workspace.status.replace(status) != status {
            refresh(self);
        }
    }

    /// Lists the group anew in this window's workspaces panel.
    pub(crate) fn refresh_workspaces_panel(&self) {
        if let Some(panel) = self.workspaces_panel() {
            panel.refresh(self);
        }
    }

    /// The workspaces panel of the window.
    pub(crate) fn workspaces_panel(&self) -> Option<Retained<crate::workspaces_panel::WorkspacesPanel>> {
        self.ivars().workspace.panel.borrow().clone()
    }

    /// Puts the workspaces panel into the sidebar, made the first time, after the pages were made anew for a folder.
    pub(in crate::window) fn install_workspaces_panel(&self) {
        let panel = self
            .ivars()
            .workspace
            .panel
            .borrow_mut()
            .get_or_insert_with(|| crate::workspaces_panel::WorkspacesPanel::new(self.mtm(), self))
            .clone();
        self.set_panel_page(Panel::Workspaces, panel.view());
        self.set_panel_accessory(Panel::Workspaces, panel.header());
        panel.refresh(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_of_one_window_is_not_kept() {
        let groups = Groups::default();
        let one = WindowId::new(1);
        assert_eq!(groups.of(one).ids(), [1]);
        groups.update(one, |group| group.add(2, None));
        assert_eq!(groups.of(WindowId::new(2)).ids(), [1, 2]);
        groups.update(one, |group| group.remove(2));
        assert!(groups.all().is_empty());
    }
}
