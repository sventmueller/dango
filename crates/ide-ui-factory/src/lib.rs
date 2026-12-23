//! The Leitstand's views (phase 13, E175, E183, E185): the panel "Software Factory" beside the activity bar with the
//! folder's orders by station, the Leitstand tab with fleet line, station strip and sortable table, the tab of each order
//! with timeline, request cards, evidence and its gate buttons G1 (approve the specification) and G2 (accept the evidence), the sheet "Neuer Auftrag", the dialog "Software
//! Factory für <Ordner>" and the items of "Ablage ▸ Auftrag". What they show is decided in [`model`] without AppKit (E98) from
//! `ide_factory`'s models; the orchestrator itself is the app's, which the crate reaches through its [`Host`] and
//! windows through `ide_ui_common::workspace_host` (E99). The app hands the crate its [`State`] where it attaches a panel or
//! builds the menus, and calls [`changed`] whenever a folder's factory took a step.
//!
//! An order's tab finds itself again by its key, which the layout keeps (E64):
//!
//! ```
//! use ide_factory::OrderId;
//!
//! let key = ide_ui_factory::order_tab_key(&OrderId("o-7".into()));
//! assert_eq!(ide_ui_factory::order_of_tab_key(&key), Some(OrderId("o-7".into())));
//! ```

mod actions;
mod board;
mod commands;
mod draft;
mod host;
mod metrics;
pub use ide_leitstand::model;
mod order;
mod order_view;
mod panel;
mod project;
mod rows;
mod table;
mod ui;

use std::path::Path;
use std::rc::Rc;

use ide_factory::OrderId;
use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

pub use host::{
    Backend, DescriptionField, FactoryHost, FieldOwner, FolderNotices, Host, KeptFile, Notification, OpenHost,
    SettingsHost, SpecAction, State, Then, ViewsHost, install, template_file, workflow_file,
};
pub use project::roles::fill as fill_choices;

/// The Leitstand tab as the layout keeps it (E64, F76).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptLeitstand {}

impl ide_layout::Kind for KeptLeitstand {
    const NAME: &'static str = "leitstand";
}

/// An order's tab as the layout keeps it, by the order's id (E64, F76).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptOrder {
    pub order: String,
}

impl ide_layout::Kind for KeptOrder {
    const NAME: &'static str = "order";
}

/// A draft's tab as the layout keeps it, by the draft's id (E64, E219).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptDraft {
    pub draft: String,
}

impl ide_layout::Kind for KeptDraft {
    const NAME: &'static str = "draft";
}

/// Puts the Leitstand panel of `window`'s folder in place.
pub fn attach(window: Workspace, state: &Rc<State>) {
    if let Some(root) = window.project_root() {
        panel::FactoryPanel::attach(window, root, state);
    }
}

/// `window`'s folder closes: its panel goes; its tabs close with the window.
pub fn window_closed(window: Workspace, state: &State) {
    state.panels.detach(window);
}

/// The factory of `root` took a step: every panel and tab of the folder shows it, and the user hears about an order
/// that began to wait, failed or is ready for acceptance (E175).
pub fn changed(state: &State, root: &Path) {
    let panel = state.panels.for_root(root).into_iter().next();
    if let Some(panel) = panel.filter(|_| host::host().factory(root).loaded()) {
        let here: Vec<String> = {
            let mut drafts = state.waiting_drafts.borrow_mut();
            let (here, rest): (Vec<_>, Vec<_>) = drafts.drain(..).partition(|(folder, _)| folder == root);
            *drafts = rest;
            here.into_iter().map(|(_, id)| id).collect()
        };
        for id in here {
            draft::open(&panel.target(), &id);
        }
    }
    for panel in state.panels.for_root(root) {
        panel.reload();
    }
    for tab in state.boards.live().into_iter().filter(|tab| tab.root() == root) {
        tab.reload();
    }
    for tab in order::for_root(state, root) {
        tab.reload();
    }
    for tab in state.drafts.live().into_iter().filter(|tab| tab.root() == root) {
        tab.take_outside_change();
        tab.show_state();
    }
    // Without a server the host answers at once and calls back in here, so nothing may be borrowed meanwhile.
    let shown = host::host().factory(root).panel().unwrap_or_default();
    let notices = state
        .notices
        .borrow_mut()
        .entry(root.to_path_buf())
        .or_default()
        .update(&shown);
    for notice in notices {
        host::host().notify(
            root,
            Notification {
                order: notice.order().clone(),
                title: notice.title().to_string(),
                body: notice.body().to_string(),
            },
        );
    }
}

/// A tab of `window` may have come to the front: the Leitstand and order tabs that missed a change out of view and
/// show now catch up on it.
pub fn came_to_front(window: Workspace, state: &State) {
    for tab in state.boards.live().into_iter().filter(|tab| tab.window() == window) {
        tab.catch_up();
    }
    for tab in state.orders.live().into_iter().filter(|tab| tab.window() == window) {
        tab.catch_up();
    }
}

/// Opens the Leitstand tab of `window`, or brings it to the front; whether it shows.
pub fn show_leitstand(window: Workspace, state: &Rc<State>) -> bool {
    state
        .panels
        .of(window)
        .is_some_and(|panel| board::show(&panel.target()))
}

/// Opens the tab of the order `order` in `window`, or brings it to the front; whether it shows.
pub fn open_order(window: Workspace, state: &Rc<State>, order: &OrderId) -> bool {
    state
        .panels
        .of(window)
        .is_some_and(|panel| order::open(&panel.target(), order))
}

/// Opens a new order's draft in a tab of `window` (E219).
pub fn new_order(window: Workspace, state: &Rc<State>) {
    if let Some(panel) = state.panels.of(window) {
        draft::new(&panel.target(), None);
    }
}

/// Opens a new order's draft filled in from an issue (E176) in a tab of `window`; whether the folder has a Leitstand.
pub fn new_order_from_issue(window: Workspace, state: &Rc<State>, prefill: model::draft::Prefill) -> bool {
    let Some(panel) = state.panels.of(window) else {
        return false;
    };
    draft::new(&panel.target(), Some(prefill));
    true
}

/// Opens the tab of the draft `id` in `window`, or brings it to the front; whether it shows.
pub fn open_draft(window: Workspace, state: &Rc<State>, id: &str) -> bool {
    let target = state.panels.of(window).map(|panel| panel.target());
    if target.as_ref().is_some_and(|target| draft::open(target, id)) {
        return true;
    }
    let Some(root) = window.project_root() else {
        return false;
    };
    if !host::host().factory(&root).loaded() {
        state.waiting_drafts.borrow_mut().push((root, id.to_string()));
    }
    false
}

/// The draft `draft` of `root` started as the order its `outcome` names, or the words of what kept it back: its tab
/// gives way to the order's or says why.
pub fn draft_started(state: &State, root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>) {
    let tab = state
        .drafts
        .live()
        .into_iter()
        .find(|tab| tab.root() == root && tab.id() == draft);
    match tab {
        Some(tab) => tab.started(outcome),
        None => changed(state, root),
    }
}

/// The key of the tab of the draft `id`, which the layout keeps (E64).
pub fn draft_of_tab_key(key: &str) -> Option<&str> {
    draft::draft_of_key(key)
}

/// Shows "Software Factory für <Ordner>" on `window`.
pub fn project_settings(window: Workspace, state: &Rc<State>) {
    if let Some(panel) = state.panels.of(window) {
        project::show(&panel.target());
    }
}

/// The key of the tab of `order`, by which the window finds it and the layout keeps it.
pub fn order_tab_key(order: &OrderId) -> String {
    order::tab_key(order)
}

/// The order of an order tab's key.
pub fn order_of_tab_key(key: &str) -> Option<OrderId> {
    order::order_of_key(key)
}

/// "Neuer Auftrag …" and the submenu "Auftrag" for the File menu; `key` gives each command's shortcut.
pub fn file_items(mtm: MainThreadMarker, key: &dyn Fn(&str) -> String, state: &Rc<State>) -> Vec<Retained<NSMenuItem>> {
    let target = state.commands.get_or_init(|| commands::OrderCommands::new(mtm, state));
    commands::items(mtm, key, target)
}

/// The wall clock in milliseconds, for how long ago something was.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The local day of the wall clock `wall`, such as `2026-11-16`, by the rule the app keys the daily account with.
pub(crate) fn local_day(wall: u64) -> String {
    let seconds = libc::time_t::try_from(wall / 1000).unwrap_or(0);
    // SAFETY: An all-zero `tm` is a valid value of the plain C struct, which `localtime_r` overwrites.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: Both pointers are to live locals of the right types for the call, which keeps neither.
    let filled = unsafe { libc::localtime_r(&raw const seconds, &raw mut tm) };
    if filled.is_null() {
        return "1970-01-01".into();
    }
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

#[cfg(feature = "selftest")]
pub mod probe;

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-06-15 12:00 UTC.
    const MIDSUMMER: u64 = 1_781_524_800_000;

    /// 2026-01-01 12:00 UTC.
    const NEW_YEAR: u64 = 1_767_268_800_000;

    const DAY: u64 = 86_400_000;

    #[test]
    fn a_day_reads_as_year_month_day_with_leading_zeros() {
        let day = local_day(MIDSUMMER);
        assert!(
            ["2026-06-14", "2026-06-15", "2026-06-16"].contains(&day.as_str()),
            "{day}"
        );
    }

    #[test]
    fn a_day_around_new_year_has_the_right_year() {
        let day = local_day(NEW_YEAR);
        assert!(
            ["2025-12-31", "2026-01-01", "2026-01-02"].contains(&day.as_str()),
            "{day}"
        );
    }

    #[test]
    fn days_two_days_apart_follow_each_other_in_text_order() {
        let mut wall = NEW_YEAR;
        let mut before = local_day(wall);
        for _ in 0..200 {
            wall += 2 * DAY;
            let day = local_day(wall);
            assert!(day > before, "{before} then {day}");
            before = day;
        }
    }

    #[test]
    fn tab_keys_of_orders_and_drafts_never_meet() {
        let order = order_tab_key(&OrderId("x".into()));
        assert_eq!(draft_of_tab_key(&order), None);
        assert_eq!(order_of_tab_key(&draft::tab_key("x")), None);
        assert_ne!(order, draft::tab_key("x"));
        assert_ne!(order, board::TAB_KEY);
    }
}
