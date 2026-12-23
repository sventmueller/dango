//! The Leitstand's views (phase 13, E175, E183, E185): the panel "Software Factory" beside the activity bar with the
//! folder's orders by station, the Leitstand tab with fleet line, station strip and sortable table, the tab of each order
//! with timeline, request cards, evidence and its gate buttons G1 (approve the specification) and G2 (accept the evidence), the sheet "Neuer Auftrag", the dialog "Software
//! Factory für <Ordner>" and the items of "Ablage ▸ Auftrag". What they show is decided in [`model`] without AppKit (E98) from
//! `ide_factory`'s models; the orchestrator itself is the app's, which the crate reaches through its [`Host`] and
//! windows through `ide_ui_common::workspace_host` (E99). The app hands the crate its [`State`] where it attaches a panel or
//! builds the menus, and calls [`changed`] whenever a folder's factory took a step.
//!
//! From the bottom up: `host`, `target` (what a view asks of the others, as the trait `Views`), `clock`, `ui`, `table`,
//! `rows` and `metrics`; `actions`; the views `project`, `draft`, `order` with `order_view`, `board` and `panel`;
//! `state`, which keeps them; `tabs`, which opens them; `views`, which answers `Views`; `commands`.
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
mod clock;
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
mod state;
mod table;
mod tabs;
mod target;
mod ui;
mod views;

use std::path::Path;
use std::rc::Rc;

use ide_factory::OrderId;
use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

pub use host::{
    Backend, DescriptionField, FactoryHost, FieldOwner, FolderNotices, Host, KeptFile, Notification, OpenHost,
    SettingsHost, SpecAction, Then, ViewsHost, install, template_file, workflow_file,
};
pub use project::roles::fill as fill_choices;
pub use state::State;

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
        tabs::attach_panel(window, root, state);
    }
}

/// `window`'s folder closes: its panel goes; its tabs close with the window.
pub fn window_closed(window: Workspace, state: &State) {
    state.panels.detach(window);
}

/// The factory of `root` took a step: every panel and tab of the folder shows it, and the user hears about an order
/// that began to wait, failed or is ready for acceptance (E175).
pub fn changed(state: &State, root: &Path) {
    views::changed(state, root);
}

/// A tab of `window` may have come to the front: the Leitstand and order tabs that missed a change out of view and
/// show now catch up on it.
pub fn came_to_front(window: Workspace, state: &State) {
    state.came_to_front(window);
}

/// Opens the Leitstand tab of `window`, or brings it to the front; whether it shows.
pub fn show_leitstand(window: Workspace, state: &Rc<State>) -> bool {
    state.panels.of(window).is_some_and(|panel| panel.target().show_board())
}

/// Opens the tab of the order `order` in `window`, or brings it to the front; whether it shows.
pub fn open_order(window: Workspace, state: &Rc<State>, order: &OrderId) -> bool {
    state
        .panels
        .of(window)
        .is_some_and(|panel| panel.target().open_order(order))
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
    views::draft_started(state, root, draft, outcome);
}

/// The key of the tab of the draft `id`, which the layout keeps (E64).
pub fn draft_of_tab_key(key: &str) -> Option<&str> {
    draft::draft_of_key(key)
}

/// Shows "Software Factory für <Ordner>" on `window`.
pub fn project_settings(window: Workspace, state: &Rc<State>) {
    if let Some(panel) = state.panels.of(window) {
        panel.target().show_project();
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
    let target = state
        .commands
        .get_or_init(|| commands::OrderCommands::new(mtm, state).into_super());
    commands::items(mtm, key, target)
}

#[cfg(feature = "selftest")]
pub mod probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_keys_of_orders_and_drafts_never_meet() {
        let order = order_tab_key(&OrderId("x".into()));
        assert_eq!(draft_of_tab_key(&order), None);
        assert_eq!(order_of_tab_key(&draft::tab_key("x")), None);
        assert_ne!(order, draft::tab_key("x"));
        assert_ne!(order, board::TAB_KEY);
    }
}
