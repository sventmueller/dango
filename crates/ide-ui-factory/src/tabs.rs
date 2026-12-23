//! Opens the Leitstand's tabs and its project dialog and keeps them in the [`State`].

use std::path::PathBuf;
use std::rc::{Rc, Weak};

use ide_factory::OrderId;
use ide_ui_common::util::guarded;
use ide_ui_common::workspace_host::{TabKind, Tabs, Workspace};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSModalResponse, NSWindow};
use splat_i18n::t;

use crate::board::{self, BoardTab};
use crate::draft::{self, DraftTab};
use crate::host::host;
use crate::model::draft::Draft;
use crate::order::{self, OrderTab};
use crate::panel::FactoryPanel;
use crate::project::ProjectSheet;
use crate::state::State;
use crate::target::{Target, Views};

/// The panel of `window` for the folder `root`, put in place of the window's Leitstand page.
pub(crate) fn attach_panel(window: Workspace, root: PathBuf, state: &Rc<State>) -> Retained<FactoryPanel> {
    state.panels.detach(window);
    let mtm = window.mtm();
    let panel = FactoryPanel::new(
        mtm,
        state.panels.next_id(),
        window,
        root,
        Rc::downgrade(state) as Weak<dyn Views>,
    );
    state.panels.insert(panel.id(), panel.clone());
    panel.show_in(window);
    panel
}

/// Opens the Leitstand tab in `target`'s window, or brings it to the front; whether it shows.
pub(crate) fn show_board(state: &State, target: &Target) -> bool {
    let window = target.window();
    if window.select_tab(board::TAB_KEY) {
        state.came_to_front(window);
        return true;
    }
    let tab = BoardTab::new(window.mtm(), target.clone());
    let Some(id) = window.add_tab(
        TabKind::Leitstand,
        Some(board::TAB_KEY.to_string()),
        t("Software Factory"),
        Retained::into_super(tab.clone()),
    ) else {
        return false;
    };
    tab.opened_as(id);
    let number = state.boards.next_id();
    state.boards.insert(number, objc2::rc::Weak::from_retained(&tab));
    tab.reload();
    true
}

/// Opens the tab of the order `id` in `target`'s window, or brings it to the front; whether it shows.
pub(crate) fn open_order(state: &State, target: &Target, id: &OrderId) -> bool {
    host().factory(target.root()).check_issue(id);
    let window = target.window();
    let key = order::tab_key(id);
    if window.select_tab(&key) {
        state.came_to_front(window);
        return true;
    }
    let tab = OrderTab::new(window.mtm(), target.clone(), id.clone());
    let title = host()
        .factory(target.root())
        .order(id)
        .map_or_else(|| id.to_string(), |d| d.title().to_string());
    let Some(tab_id) = window.add_tab(TabKind::Order, Some(key), &title, Retained::into_super(tab.clone())) else {
        return false;
    };
    tab.opened_as(tab_id);
    let number = state.orders.next_id();
    state.orders.insert(number, objc2::rc::Weak::from_retained(&tab));
    tab.reload();
    true
}

/// Opens the tab of the order `id` at its diff, for an order whose worktree no other view reaches.
pub(crate) fn open_review(state: &State, target: &Target, id: &OrderId) {
    if !open_order(state, target, id) {
        return;
    }
    let window = target.window();
    if let Some(tab) = (state.orders.live().into_iter()).find(|tab| tab.window() == window && tab.order() == id) {
        tab.scroll_to_review();
    }
}

/// Opens the tab of `draft` in `target`'s window, or brings it to the front; whether it shows.
pub(crate) fn show_draft(state: &State, target: &Target, draft: Draft) -> bool {
    let window = target.window();
    let key = draft::tab_key(draft.id());
    if window.select_tab(&key) {
        return true;
    }
    let label = draft.label();
    let tab = DraftTab::new(window.mtm(), target.clone(), draft);
    let Some(tab_id) = window.add_tab(TabKind::Order, Some(key), &label, Retained::into_super(tab.clone())) else {
        return false;
    };
    tab.opened_as(tab_id);
    let number = state.drafts.next_id();
    state.drafts.insert(number, objc2::rc::Weak::from_retained(&tab));
    tab.focus_title();
    true
}

/// Shows "Software Factory für <Ordner>" on `target`'s window.
pub(crate) fn show_project(state: &Weak<State>, target: &Target) {
    let window = target.window();
    let Some(parent) = window.window() else { return };
    if parent.attachedSheet().is_some() {
        return;
    }
    begin_project(state, target, &parent, window.mtm());
}

fn begin_project(state: &Weak<State>, target: &Target, parent: &NSWindow, mtm: MainThreadMarker) {
    let sheet = ProjectSheet::new(mtm, target.clone());
    if let Some(state) = state.upgrade() {
        let number = state.projects.next_id();
        state.projects.insert(number, objc2::rc::Weak::from_retained(&sheet));
    }
    let (kept, state) = (sheet.clone(), state.clone());
    // The handler holds the sheet until it ends, since the panel holds its controls' target only weakly.
    let done = block2::RcBlock::new(move |_response: NSModalResponse| {
        guarded((), || {
            let target = kept.target().clone();
            if kept.takes_reopening()
                && let Some(parent) = target.window().window()
            {
                begin_project(&state, &target, &parent, kept.mtm());
            }
        });
    });
    parent.beginSheet_completionHandler(sheet.sheet_window(), Some(&done));
}
