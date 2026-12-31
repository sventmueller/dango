//! Workspaces (E202): windows hold workspaces, workspaces hold tabs. A workspace is a folder window controller with its
//! own tab group; the workspaces of one window share its place on screen, of which one shows, listed in the sidebar's
//! workspaces panel. A switch brings one tab group back at the place of the one that shows and takes that one off
//! screen, as Tapa does, so what runs in either keeps running. The model of `ide_workspaces` decides; while the
//! workspaces symbol is hidden, every workspace has a window of its own as before.

mod central;
mod closing;
mod coming;
mod companion;
mod exchange;
mod listed;
mod panel;
mod remote;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod swap;

pub(crate) use companion::terminals;
pub(crate) use listed::{entry_of as listed_entry, listed_as};

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_common::workspace_host::{WindowId, WorkspaceId};
use ide_ui_workspaces::panel::WorkspacesPanel;
use ide_workspaces::windows::{Window, Windows};
use ide_workspaces::{LastTab, Policy, Trust};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::flow::{Shown, Switch, switch};
use super::{Panel, WindowController, activity_bar};
use crate::util::FlagGuard;
use crate::window::AppContext;
pub(crate) use central::{
    central_changed, come_to_central, do_with_draft, draft_can, may_step, show_central, show_list, write_to_central,
};
pub(crate) use closing::{closes_app_instead, closes_group_instead, quit};
pub(crate) use coming::Coming;
pub(crate) use ide_ui_workspaces::panel::Status;
use ide_window_model::launch::front_of_group;
pub(crate) use remote::{ask_for_machine, open_remote};
pub(crate) use swap::open_behind;

/// How Dango's windows and workspaces behave where the apps differ: no pinned workspace, the last tab leaves the welcome
/// tab, the last window quits the app while workspaces are on, they can be turned off, and trust is kept per folder.
pub(crate) const POLICY: Policy = Policy {
    pinned_first: false,
    last_tab: LastTab::Stays,
    last_window_quits: true,
    switchable: true,
    trust: Trust::PerFolder,
};

/// The windows of more than one workspace, each a place they share; a workspace in none has a window of its own.
#[derive(Default)]
pub(crate) struct Groups {
    windows: RefCell<Windows>,
    /// The workspaces a launch has yet to put back.
    coming: RefCell<Vec<Coming>>,
    /// The workspace still to come back that a click asked for.
    wanted: Cell<Option<u64>>,
    /// What the agent tabs' notifications said.
    #[cfg(feature = "selftest")]
    notices: RefCell<Vec<ide_ui_common::notify::Message>>,
}

impl Groups {
    /// The window of workspace `id`, else one of it alone.
    pub(crate) fn of(&self, id: WindowId) -> Window {
        self.windows.borrow().of(id.get())
    }

    /// Every window of more than one workspace.
    pub(crate) fn all(&self) -> Vec<Window> {
        self.windows.borrow().all().to_vec()
    }

    /// Changes the window of workspace `id`, one of it alone if it has none; a window left with one workspace or none
    /// is one of its own again.
    fn update<R>(&self, id: WindowId, change: impl FnOnce(&mut Window) -> R) -> R {
        self.windows.borrow_mut().update(id.get(), change)
    }

    /// Puts the windows back as a launch found them.
    fn set(&self, windows: Vec<Window>) {
        self.windows.borrow_mut().set(windows);
    }

    fn clear(&self) -> Vec<Window> {
        self.windows.borrow_mut().clear()
    }
}

/// A window's part in its group: what it kept while off screen, and what waits for it to show.
#[derive(Default)]
pub(in crate::window) struct State {
    /// Whether the window is the central workspace rather than a project's.
    central: bool,
    /// What the window kept to come back as it was, while it is off screen.
    away: RefCell<Option<swap::Away>>,
    /// Whether the window's close button was clicked, so its last tab closes the window.
    closing_window: Cell<bool>,
    /// Whether a close of the whole group was asked for and not answered yet.
    group_close_asked: Cell<bool>,
    /// The state its documents last reported, so that the workspaces panel follows only a change: none, working,
    /// or waiting for the user.
    status: Cell<Status>,
    panel: RefCell<Option<Retained<WorkspacesPanel>>>,
    /// What waits, runs and comes next in every project, once the window's sidebar showed it.
    overview: RefCell<Option<Retained<NSView>>>,
    /// The server's workspace to remove once the window closed: an added server's key, none for this Mac's, and the
    /// id there.
    removing: RefCell<Option<(Option<String>, String)>>,
}

/// Whether workspaces are on: their symbol shows in the activity bar.
pub(crate) fn enabled() -> bool {
    POLICY.enabled(!activity_bar::hidden().contains(&Panel::Workspaces))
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

/// The rows of the workspaces panel of `controller`'s window, in its order.
pub(crate) fn rows(controller: &WindowController) -> Vec<ide_ui_workspaces::panel::Row> {
    let groups = controller.context().workspaces();
    let group = groups.of(controller.id());
    let main = is_main_group(controller);
    let mut rows: Vec<_> = members(controller)
        .iter()
        .filter(|member| !member.workspace().is_central())
        .filter(|member| !main || listed::server_of(member).is_none())
        .map(|member| member_row(controller, member))
        .collect();
    coming::insert_rows(groups, &group, &mut rows);
    if is_main_group(controller) {
        listed::add_rows(controller, &mut rows);
    }
    rows
}

fn member_row(controller: &WindowController, member: &WindowController) -> ide_ui_workspaces::panel::Row {
    let selected = controller.context().workspaces().of(controller.id()).selected();
    ide_ui_workspaces::panel::Row {
        id: WorkspaceId::new(member.id().get()),
        title: title_of(member),
        folder: member
            .folder()
            .project()
            .filter(|_| crate::window::remote_of(member).is_none()),
        remote: crate::window::remote_of(member).map(|remote| crate::window::remote::row(&remote)),
        status: member.workspace().status(),
        shown: selected.map_or(member.id() == controller.id(), |id| id == member.id().get()),
        trusted_on_phone: (crate::window::remote_of(member).is_none())
            .then(|| member.folder().project())
            .flatten()
            .and_then(|folder| controller.context().server_workspaces().entry_of(&folder))
            .is_some_and(|entry| entry.trusted_on_phone()),
    }
}

/// Whether `controller`'s group is the main one, of the window opened first, whose panel lists the workspaces of the
/// server without a window, and which the workspaces of a closed group join.
pub(crate) fn is_main_group(controller: &WindowController) -> bool {
    let cx = controller.context();
    let first = (cx.windows().all().into_iter())
        .filter(|window| !window.is_closed())
        .min_by_key(|window| window.id().get());
    first.is_some_and(|first| cx.workspaces().of(first.id()).contains(controller.id().get()))
}

/// Shows workspace `target`: a window that shows comes to the front; else its windows come back at the place of the
/// workspace of its group that shows, which leaves the screen. In full screen its tabs move into that one's windows,
/// which stay in their Space, and a sheet on them keeps the switch from happening.
pub(crate) fn show(target: &WindowController) {
    let cx = target.context();
    let group = cx.workspaces().of(target.id());
    let shown = group
        .selected()
        .filter(|id| *id != target.id().get())
        .and_then(|id| cx.windows().get(id))
        .filter(|member| !member.workspace().is_away() && !member.is_closed());
    let state = shown.as_ref().map(|shown| Shown {
        full_screen: shown.workspace().in_full_screen(),
        asks: exchange::blocked(shown),
    });
    let switch = switch(
        target.workspace().is_on_screen(),
        target.workspace().is_away(),
        state.as_ref(),
    );
    if switch == Switch::Refused {
        objc2_app_kit::NSBeep();
        return;
    }
    cx.workspaces()
        .update(target.id(), |group| group.select(target.id().get()));
    match (switch, shown) {
        (Switch::Exchange, Some(shown)) => exchange::exchange(&shown, target),
        (Switch::Swap, Some(shown)) => swap::swap(&shown, target),
        (Switch::ComeBack, _) => {
            let place = target.window().map(|window| window.frame());
            if let Some(place) = place {
                target.workspace().come_back_at(place, None, None);
            }
        }
        _ => {
            if let Some(window) = target.window() {
                window.makeKeyAndOrderFront(None);
            }
        }
    }
    refresh(target);
    crate::window::record::changed();
}

/// Shows the workspace `step` places after the one of `controller`'s group that shows, around the end.
pub(crate) fn step(controller: &WindowController, step: isize) {
    let cx = controller.context();
    let next = central::step(controller, step);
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
    if let Some(open) = cx.windows().find(|w| w.folder().project().as_deref() == Some(&*folder)) {
        open.bring_to_front();
        return open;
    }
    let controller = WindowController::new(&cx, front.mtm(), Some(folder));
    super::agent_choices::refresh(&cx);
    cx.workspaces()
        .update(front.id(), |group| group.add(controller.id().get(), None));
    central::keep_last(&controller);
    show(&controller);
    controller.restoring().open_layout();
    crate::window::record::changed();
    controller
}

/// Lets the user pick a folder and opens it as a workspace of `controller`'s group.
pub(crate) fn ask_for_folder(controller: &WindowController) {
    if let Some(folder) = ide_ui_workspaces::panel::choose_folder(controller.mtm()) {
        crate::window::open_project_from(controller.context(), folder, Some(objc2::Message::retain(controller)));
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
        let mut group = Window::default();
        for member in &members {
            group.push(member.controller.id().get(), member.name.clone());
        }
        let states: Vec<(bool, bool)> = (members.iter())
            .map(|member| (member.shown, member.controller.workspace().is_on_screen()))
            .collect();
        let front = front_of_group(&states).and_then(|at| members.get(at));
        for member in &members {
            let is_front = front.is_some_and(|front| front.controller.id() == member.controller.id());
            if !is_front || !member.controller.workspace().is_on_screen() {
                member.controller.workspace().take_away();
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
        if !front.workspace().is_on_screen() {
            show(&front);
        }
        refresh(&front);
    }
}

/// Adds `controller`, a workspace a launch put back after the one of its group that shows, off screen at `index` among
/// the workspaces of `front`'s group; `front_name` is the name of `front`.
pub(crate) fn rejoin(
    front: &WindowController,
    front_name: Option<&str>,
    controller: &WindowController,
    name: Option<String>,
    index: usize,
) {
    let id = controller.id().get();
    front.context().workspaces().update(front.id(), |group| {
        if group.len() == 1
            && let Some(front_name) = front_name
        {
            group.rename(front.id().get(), front_name);
        }
        group.push(id, name);
        group.move_to(id, index);
    });
    central::keep_last(front);
    controller.workspace().take_away();
    refresh(front);
}

/// Gives workspace `id` the name `name`; an empty one goes back to the folder's. The server names a listed one, at
/// once here and on every client once it did.
pub(crate) fn rename(controller: &WindowController, name: &str) {
    if listed::read_only(controller) {
        return;
    }
    controller
        .context()
        .workspaces()
        .update(controller.id(), |group| group.rename(controller.id().get(), name));
    if let Some(entry) = listed::entry_of(controller) {
        controller
            .context()
            .beyond()
            .workspaces
            .rename(controller.context(), &entry.id, name);
    }
    refresh(controller);
    crate::window::record::changed();
}

/// Gives `controller`, which a launch put back in a window of its own, the name `name` it had.
pub(crate) fn restore_name(controller: &WindowController, name: &str) {
    let id = controller.id();
    controller
        .context()
        .workspaces()
        .update(id, |group| group.rename(id.get(), name));
    refresh(controller);
}

/// Moves `controller`'s workspace to `index` among its group's, and on the server's list beside the same neighbours.
pub(crate) fn move_to(controller: &WindowController, index: usize) {
    if listed::read_only(controller) {
        return;
    }
    controller
        .context()
        .workspaces()
        .update(controller.id(), |group| group.move_to(controller.id().get(), index));
    listed::moved(controller);
    refresh(controller);
    crate::window::record::changed();
}

/// The name the user gave `controller`'s workspace: the server's for a listed one, unless that is the folder's.
pub(crate) fn name_of(controller: &WindowController) -> Option<String> {
    if controller.workspace().is_central() {
        return Some(t("Zentrale").to_owned());
    }
    if let Some(entry) = listed::entry_of(controller) {
        let folder = super::folder_name(&entry.folder);
        return (entry.name != folder).then_some(entry.name);
    }
    controller
        .context()
        .workspaces()
        .of(controller.id())
        .name(controller.id().get())
}

/// The name `controller`'s workspace shows: the user's, else its folder's.
pub(crate) fn title_of(controller: &WindowController) -> String {
    ide_workspaces::windows::title(
        name_of(controller).as_deref(),
        controller.folder().project().as_deref(),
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
        window.sidebar().leave_out_symbols(&hidden);
    }
    if hidden.contains(&Panel::Workspaces) {
        closing::come_apart(cx);
    }
}

/// Lists the group of `controller` anew in the workspaces panel of each of its windows, and names them anew.
pub(crate) fn refresh(controller: &WindowController) {
    for member in members(controller) {
        member.folder().update_title();
        member.workspace().refresh_panel();
    }
}

/// A window as a workspace of its group, with what it keeps while off screen.
pub(crate) struct Workspace<'a> {
    controller: &'a WindowController,
    state: &'a State,
}

impl WindowController {
    pub(crate) fn workspace(&self) -> Workspace<'_> {
        Workspace {
            controller: self,
            state: &self.ivars().workspace,
        }
    }
}

impl<'a> Workspace<'a> {
    /// Counts the whole window as closing, so that its last tab takes it along, until the guard drops.
    pub(in crate::window) fn whole_window_closes(&self) -> FlagGuard<'a> {
        FlagGuard::raise(&self.state.closing_window)
    }

    /// Whether the window is off screen as a workspace that does not show.
    pub(crate) fn is_away(&self) -> bool {
        self.state.away.borrow().is_some()
    }

    pub(in crate::window) fn is_on_screen(&self) -> bool {
        !self.is_away() && self.controller.window().is_some_and(|window| window.isVisible())
    }

    pub(in crate::window) fn in_full_screen(&self) -> bool {
        self.controller.window().is_some_and(|window| {
            window
                .styleMask()
                .contains(objc2_app_kit::NSWindowStyleMask::FullScreen)
        })
    }

    /// What the documents of the window report, the most pressing first.
    pub(crate) fn status(&self) -> Status {
        Status::of(
            self.controller
                .tabs()
                .documents()
                .iter()
                .map(|document| document.status()),
        )
    }

    /// A document's dot changed: the workspaces panels of the group follow when the workspace's state did.
    pub(in crate::window) fn status_may_have_changed(&self) {
        ide_ui_companion::changed(self.controller.context().companion());
        let status = self.status();
        if self.state.status.replace(status) != status {
            for member in members(self.controller) {
                member.workspace().refresh_panel();
            }
        }
    }

    /// Lists the group anew in this window's workspaces panel; off screen it waits until the window comes forward.
    pub(crate) fn refresh_panel(&self) {
        if self.is_away() {
            return;
        }
        if let Some(panel) = self.panel() {
            panel.refresh();
        }
    }

    pub(crate) fn panel(&self) -> Option<Retained<WorkspacesPanel>> {
        self.state.panel.borrow().clone()
    }

    /// Puts the workspaces panel into the sidebar, made the first time, after the pages were made anew for a folder.
    pub(in crate::window) fn install_panel(&self) {
        let panel = self
            .state
            .panel
            .borrow_mut()
            .get_or_insert_with(|| {
                WorkspacesPanel::new(
                    self.controller.mtm(),
                    Rc::new(panel::Owner(objc2::rc::Weak::from(self.controller))),
                )
            })
            .clone();
        self.controller
            .sidebar()
            .set_panel_page(Panel::Workspaces, panel.view());
        self.controller
            .sidebar()
            .set_panel_accessory(Panel::Workspaces, panel.header());
        panel.refresh();
        self.place_overview();
    }
}
