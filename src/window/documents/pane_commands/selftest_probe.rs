//! What the self-test does with the panes' commands, kept out of their production code.

use super::{Side, TabId, WindowController};

/// The panes of the tab in front in a line, as `Panes::shape` writes them.
pub(crate) fn pane_shape(controller: &WindowController) -> String {
    controller
        .tabs()
        .current()
        .map(|tab| tab.panes.shape())
        .unwrap_or_default()
}

/// Whether each pane of the tab in front shows its bar and shows at all.
pub(crate) fn pane_bars(controller: &WindowController) -> Vec<(bool, bool)> {
    controller
        .tabs()
        .current()
        .map(|tab| tab.panes.bars_and_shown())
        .unwrap_or_default()
}

/// Splits the active pane, as the menu's command does.
pub(crate) fn split_pane(controller: &WindowController, side: Side) {
    controller.panes().split_active(side);
}

/// Fills the tab with the active pane, or shows the others again, as the menu's command does.
pub(crate) fn zoom_pane(controller: &WindowController) {
    controller.panes().toggle_zoom();
}

/// Closes the active pane, as the menu's command does.
pub(crate) fn close_pane(controller: &WindowController) {
    controller.panes().close_active();
}

/// Lets go of the tab of `id` dragged to `x` and `y` of the documents of the pane `number`.
pub(crate) fn drop_tab_on_pane(controller: &WindowController, id: TabId, number: usize, x: f64, y: f64) {
    let point = controller
        .tabs()
        .current()
        .and_then(|tab| tab.panes.point_in(number, x, y));
    if let Some(point) = point {
        controller.panes().drag_tab(id, point);
        controller.panes().drop_tab(id, point);
    }
}

/// The number of the pane of the tab in front that holds `id`.
pub(crate) fn pane_of(controller: &WindowController, id: TabId) -> Option<usize> {
    controller
        .tabs()
        .current()?
        .panes
        .of_document(id)
        .map(|pane| pane.number())
}

/// The titles of the menu an Option-Shift click on a file in the tree opens now.
pub(crate) fn file_pane_menu(controller: &WindowController) -> Vec<String> {
    let choices = controller.panes().choices();
    crate::window::folder::selftest_probe::with_file_tree(controller, |files| {
        ide_ui_files::probe::pane_menu_titles(files, &choices)
    })
    .unwrap_or_default()
}

/// Clicks the file `path` in the tree with Option; whether the tree took the click as one on a file.
pub(crate) fn option_click_file(controller: &WindowController, path: &std::path::Path) -> bool {
    crate::window::folder::selftest_probe::with_file_tree(controller, |files| {
        ide_ui_files::probe::option_click(files, path)
    })
    .unwrap_or(false)
}

/// Picks the pane numbered `number` from the tree's Option-Shift menu of the file `path`.
pub(crate) fn choose_pane_for_file(controller: &WindowController, path: &std::path::Path, number: usize) {
    let number = isize::try_from(number).unwrap_or(0);
    crate::window::folder::selftest_probe::with_file_tree(controller, |files| {
        ide_ui_files::probe::choose_pane(files, path, number)
    });
}

/// Clicks the tab of the document `id` in its pane's bar, `count` times in a row.
pub(crate) fn click_pane_tab(controller: &WindowController, id: TabId, count: isize) {
    controller.panes().tab_clicked(id, count);
}

/// Whether the pane of `id` holds other documents too, as the bar's context menu asks.
pub(crate) fn pane_has_more(controller: &WindowController, id: TabId) -> bool {
    controller.panes().holds_more(id)
}

/// Closes the other documents of the pane of `id`, as the bar's context menu does.
pub(crate) fn close_others_in_pane(controller: &WindowController, id: TabId) {
    controller.panes().close_other_tabs(id);
}

/// Moves `id` into a new pane at `side`, as the bar's context menu does.
pub(crate) fn split_off_pane(controller: &WindowController, id: TabId, side: Side) {
    controller.panes().split_off(id, side);
}

/// Closes the pane numbered `number`, as its bar's close button does.
pub(crate) fn close_pane_numbered(controller: &WindowController, number: usize) {
    controller.panes().close_by_tag(isize::try_from(number).ok());
}

/// Brings the document `step` places away in the active pane to the front, as the menu's command does.
pub(crate) fn step_pane_tab(controller: &WindowController, step: isize) {
    controller.panes().select_tab_relative(step);
}

/// The panes of the tab in front, the documents of the active one and whether it fills the tab, as the menu asks.
pub(crate) fn pane_menu_state(controller: &WindowController) -> Option<(usize, usize, bool)> {
    let room = controller.panes().room();
    controller.tabs().current()?;
    Some((room.panes, room.documents, room.zoomed))
}

/// The side a split from the toolbar goes to with the keys held now.
pub(crate) fn split_side() -> Side {
    super::side_with_option()
}

/// Runs `open`, which opens a document, so that the document shows in a new pane right of the document `anchor`.
pub(crate) fn open_beside(controller: &WindowController, anchor: TabId, open: impl FnOnce()) {
    controller.tabs().open_split(anchor, Side::Right, open);
    controller.tabs().settle_split();
}
