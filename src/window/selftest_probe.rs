//! What the self-test reads from and does with a window, through the code its controls run.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::{Panel, TabId, WindowController, new_tab_button, tabs};
use crate::util::ns;

pub(crate) use super::documents::{
    choose_pane_for_file, click_pane_tab, close_others_in_pane, close_pane, close_pane_numbered, drop_tab_on_pane,
    file_pane_menu, open_beside, option_click_file, pane_bars, pane_has_more, pane_menu_state, pane_of, pane_shape,
    split_off_pane, split_pane, split_side, step_pane_tab, zoom_pane,
};
pub(crate) use super::folder::{
    click_in_tree, close_quick_open, quick_open_hits, quick_open_row, quick_open_status, quick_open_with, search_panel,
    select_in_tree, tree_rows,
};
pub(crate) use super::inspector::{inspector_shown, inspector_states, inspector_width, set_inspector_width};
pub(crate) use super::sidebar::{
    activity_button_count, activity_menu, files_header_button, git_symbol_count, panel_page, panel_seen, panel_title,
    panel_title_row, push_sidebar_below_toolbar, set_sidebar_width, shown_symbols, sidebar_top, sidebar_window,
    symbol_tip, workspaces_rule_shown,
};
pub(crate) use super::workspaces::{
    close_front_tab_window, drop_front_tab_window, listed_in_window_menu, screen_frame, windows_on_screen,
    workspace_folders,
};

/// Where each window tab's window of `controller` stands, in the order of the tab bar.
pub(crate) fn tab_frames(controller: &WindowController) -> Vec<objc2_foundation::NSRect> {
    controller
        .ordered_tabs()
        .iter()
        .map(|tab| tab.window().frame())
        .collect()
}

/// Moves the window of `controller`'s tab in front by `by` points right and down, as dragging its title bar does;
/// the other tabs' windows follow only once they come to the front.
pub(crate) fn move_front_tab(controller: &WindowController, by: f64) {
    if let Some(tab) = controller.current_tab() {
        let mut frame = tab.window().frame();
        frame.origin.x += by;
        frame.origin.y -= by;
        tab.window().setFrame_display(frame, false);
    }
}

/// The kind and the view of each tab of `controller`, in the order of the tab bar.
pub(crate) fn tab_views(controller: &WindowController) -> Vec<(super::TabKind, Retained<NSView>)> {
    controller
        .documents()
        .iter()
        .map(|document| (document.kind, document.view.clone()))
        .collect()
}

/// "Alle Fenster zusammenführen" as the window menu sends it to `controller`.
pub(crate) fn merge_all_windows(controller: &WindowController) {
    super::documents::merge_tabs(controller);
}

/// The colour of the dot the document `id` has for its window tab.
pub(crate) fn tab_dot(controller: &WindowController, id: TabId) -> Option<Retained<objc2_app_kit::NSColor>> {
    controller.tab_of_document(id)?.document(id)?.status_colour()
}

/// The progress ring the window tab of the document `id` shows beside its title.
pub(crate) fn tab_ring(controller: &WindowController, id: TabId) -> Option<crate::terminal::Ring> {
    controller.tab_of_document(id)?.shown_ring()
}

/// The agents the menu of new tabs lists under "In eigenem Worktree".
pub(crate) fn worktree_menu_titles(controller: &WindowController) -> Vec<String> {
    menu_titles(&crate::window::new_tab_menu(controller), &[t("In eigenem Worktree")])
}

pub(crate) fn inspect(controller: &WindowController) -> Inspection {
    Inspection {
        activity_buttons: crate::window::activity_button_count(controller),
        panel: controller.sidebar().shown_panel(),
        panel_title: crate::window::panel_title(controller),
        tabs: crate::window::tab_count(controller),
        new_tab_items: menu_titles(&crate::window::new_tab_menu(controller), &[]),
        sidebar_width: controller.current_tab().map_or(0.0, |tab| tab.sidebar_width()),
    }
}

/// The titles in the submenu of `menu` that `path` names by the titles of its parents.
fn menu_titles(menu: &objc2_app_kit::NSMenu, path: &[&str]) -> Vec<String> {
    let mut menu = objc2::Message::retain(menu);
    for title in path {
        let next = menu
            .itemArray()
            .iter()
            .find(|item| item.title().to_string() == *title)
            .and_then(|item| item.submenu());
        let Some(next) = next else { return Vec::new() };
        menu = next;
    }
    menu.itemArray()
        .iter()
        .filter(|item| !item.isSeparatorItem())
        .map(|item| item.title().to_string())
        .collect()
}

pub(crate) fn has_sheet(controller: &WindowController) -> bool {
    controller.window().is_some_and(|w| w.attachedSheet().is_some())
}

pub(crate) fn tab_count(controller: &WindowController) -> usize {
    controller.documents().len()
}

/// The view of the document commands act on.
pub(crate) fn selected_view(controller: &WindowController) -> Option<Retained<NSView>> {
    controller.current_tab()?.focused().map(|doc| doc.view.clone())
}

/// The titles of all documents, tab by tab.
pub(crate) fn tab_titles(controller: &WindowController) -> Vec<String> {
    controller.documents().iter().map(|doc| doc.title()).collect()
}

/// The titles of each window tab's documents, in the order of the tab bar.
pub(crate) fn window_tabs(controller: &WindowController) -> Vec<Vec<String>> {
    controller
        .ordered_tabs()
        .iter()
        .map(|tab| tab.documents().iter().map(|doc| doc.title()).collect())
        .collect()
}

/// The numbers of each window tab's documents.
pub(crate) fn window_tab_ids(controller: &WindowController) -> Vec<Vec<TabId>> {
    controller
        .ordered_tabs()
        .iter()
        .map(|tab| tab.documents().iter().map(|doc| doc.id).collect())
        .collect()
}

/// What each native tab says: its title, its tooltip and whether it shows unsaved changes.
pub(crate) fn native_tabs(controller: &WindowController) -> Vec<(String, String, bool)> {
    controller
        .ordered_tabs()
        .iter()
        .map(|tab| {
            let native = tab.window().tab();
            (
                native.title().to_string(),
                native.toolTip().to_string(),
                tab.window().isDocumentEdited(),
            )
        })
        .collect()
}

/// Whether each tab, in the order of the tab bar, shows an icon before its title.
pub(crate) fn tab_icons(controller: &WindowController) -> Vec<bool> {
    controller
        .ordered_tabs()
        .iter()
        .map(|tab| {
            tab.window()
                .tab()
                .attributedTitle()
                .is_some_and(|title| title.string().to_string().starts_with('\u{fffc}'))
        })
        .collect()
}

/// The left document's share of each window tab that shows two.
pub(crate) fn tab_shares(controller: &WindowController) -> Vec<Option<f64>> {
    controller.ordered_tabs().iter().map(|tab| tab.share()).collect()
}

/// Whether each tab, in the order of the tab bar, shows the picture of the sidebar in its place.
pub(crate) fn sidebar_pictures(controller: &WindowController) -> Vec<bool> {
    controller
        .ordered_tabs()
        .iter()
        .map(|tab| tab.shows_picture())
        .collect()
}

/// Whether the window in front shows its tab bar.
pub(crate) fn tab_bar_visible(controller: &WindowController) -> bool {
    controller
        .window()
        .and_then(|window| window.tabGroup())
        .is_some_and(|group| group.isTabBarVisible())
}

/// Opens the menu of new tabs, as ⌘T does; the controller-test only records it.
pub(crate) fn open_new_tab_menu(controller: &WindowController) {
    new_tab_button::open(controller);
}

/// Brings the next tab to the front, as ⇧⌘] does.
pub(crate) fn select_next_tab(controller: &WindowController) {
    controller.select_relative(true);
}

/// Moves the window tab in front to place `index` of its tab bar, as dragging its tab there does.
pub(crate) fn move_front_tab_to(controller: &WindowController, index: usize) {
    let Some(tab) = controller.current_tab() else { return };
    if let Some(group) = tab.window().tabGroup() {
        group.insertWindow_atIndex(&tab.window(), isize::try_from(index).unwrap_or(0));
    }
}

/// Closes every tab of the window in front, as ⇧⌘W does.
pub(crate) fn close_all_tabs(controller: &WindowController) {
    controller.close_window();
}

/// Clicks the close button of the window in front with the mouse, which closes its whole tab group; whether it
/// had one.
pub(crate) fn click_close_button(controller: &WindowController) -> bool {
    let Some(window) = controller.window() else {
        return false;
    };
    let Some(button) = window.standardWindowButton(objc2_app_kit::NSWindowButton::CloseButton) else {
        return false;
    };
    let bounds = button.bounds();
    let center = objc2_foundation::NSPoint::new(bounds.size.width / 2.0, bounds.size.height / 2.0);
    post_click(&window, button.convertPoint_toView(center, None));
    true
}

/// Sets the left document's share of the tab that shows the document `id` beside another.
pub(crate) fn set_share_of(controller: &WindowController, id: TabId, share: f64) {
    if let Some(tab) = controller.tab_of_document(id) {
        tab.set_share(share);
    }
}

/// What the actions marked since the last reading came to.
pub(crate) fn take_ticks(controller: &WindowController) -> super::TickReading {
    controller.ivars().ticks.take()
}

/// The menu of new tabs, filled as when the "+" opens it.
pub(crate) fn new_tab_menu(controller: &WindowController) -> Retained<objc2_app_kit::NSMenu> {
    let menu = tabs::new_tab_menu(controller.mtm(), &super::agent_choices::for_window(controller));
    tabs::fill_new_tab_menu(controller, &menu);
    menu
}

/// Makes the menu of new tabs only recorded from now on, never shown, so the controller-test can ask for it.
pub(crate) fn record_new_tab_menu(controller: &WindowController) {
    new_tab_button::record_only(controller.context().new_tab_menu());
}

/// Whether the menu of new tabs was asked for since the last call, and whether below the "+".
pub(crate) fn new_tab_menu_recorded(controller: &WindowController) -> Option<bool> {
    new_tab_button::take_recorded(controller.context().new_tab_menu())
}

/// Moves the keyboard focus to the other document of the tab in front, as the menu command does.
pub(crate) fn focus_next_panel(controller: &WindowController) {
    if let Some(tab) = controller.current_tab() {
        tab.focus_next_pane();
    }
}

/// The title of each document, tab by tab, whether it is the preview document, and the tooltip of its tab.
pub(crate) fn tab_previews(controller: &WindowController) -> Vec<(String, bool, String)> {
    controller
        .ordered_tabs()
        .iter()
        .flat_map(|tab| {
            let tip = tab.window().tab().toolTip().to_string();
            tab.documents()
                .into_iter()
                .map(move |doc| (doc.title(), doc.is_preview(), tip.clone()))
        })
        .collect()
}

/// The view of the folder tree.
pub(crate) fn file_tree_outline(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSOutlineView>> {
    super::folder::file_tree_view(controller)
}

/// The size of the text of the title of the native tab in front.
pub(crate) fn tab_title_points(controller: &WindowController) -> f64 {
    let Some(title) = controller
        .current_tab()
        .and_then(|tab| tab.window().tab().attributedTitle())
    else {
        return 0.0;
    };
    let last = title.length().saturating_sub(1);
    // SAFETY: NSFontAttributeName is a constant AppKit sets when it loads, the index lies inside the title, and a
    // null range asks for none.
    let font = unsafe {
        title.attribute_atIndex_effectiveRange(objc2_app_kit::NSFontAttributeName, last, std::ptr::null_mut())
    };
    font.and_then(|font| font.downcast::<objc2_app_kit::NSFont>().ok())
        .map_or(0.0, |font| font.pointSize())
}

/// The narrowest and widest the user may drag the sidebar of the window tab of document `id` to now.
pub(crate) fn sidebar_range_of(controller: &WindowController, id: TabId) -> Option<(f64, f64)> {
    controller.tab_of_document(id).map(|tab| tab.sidebar_range())
}

/// Moves the sidebar's edge in the window tab in front to `width`, as a drag of it does, and gives the width the
/// sidebar took and the narrowest it may take.
pub(crate) fn drag_sidebar(controller: &WindowController, width: f64) -> Option<(f64, f64)> {
    controller
        .current_tab()
        .map(|tab| (tab.drag_sidebar(width), tab.sidebar_range().0))
}

/// Folds the sidebar away or back, as ⌃⌘S does.
pub(crate) fn toggle_sidebar(controller: &WindowController) {
    if let Some(tab) = controller.current_tab() {
        tab.toggle_sidebar();
    }
}

/// Whether the sidebar of the tab in front is folded away.
pub(crate) fn sidebar_folded(controller: &WindowController) -> bool {
    controller.current_tab().is_some_and(|tab| tab.sidebar_collapsed())
}

/// Clicks the tab bar's "+" with the mouse, a press and a release at once, as the user does.
pub(crate) fn click_plus(controller: &WindowController) -> bool {
    let Some(window) = controller.window() else {
        return false;
    };
    let Some(button) = new_tab_button::plus_button(&window) else {
        return false;
    };
    let bounds = button.bounds();
    let center = objc2_foundation::NSPoint::new(bounds.size.width / 2.0, bounds.size.height / 2.0);
    post_click(&window, button.convertPoint_toView(center, None));
    true
}

/// The entries of the "+"'s menu.
pub(crate) fn plus_menu_titles(controller: &WindowController) -> Vec<String> {
    menu_titles(&new_tab_button::menu_for(controller), &[])
}

/// The entries of the "+"'s menu that do something, each as the titles that lead to it and its action, with
/// whether it is enabled.
pub(crate) fn plus_menu_entries(controller: &WindowController) -> Vec<(Vec<String>, String, bool)> {
    fn walk(menu: &objc2_app_kit::NSMenu, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, String, bool)>) {
        menu.update();
        for item in menu.itemArray().iter() {
            if item.isSeparatorItem() || item.isHidden() {
                continue;
            }
            path.push(item.title().to_string());
            if let Some(submenu) = item.submenu() {
                walk(&submenu, path, out);
            } else if let Some(action) = item.action() {
                out.push((
                    path.clone(),
                    action.name().to_string_lossy().into_owned(),
                    item.isEnabled(),
                ));
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(&new_tab_button::menu_for(controller), &mut Vec::new(), &mut out);
    out
}

/// The title of the document in front.
pub(crate) fn front_title(controller: &WindowController) -> Option<String> {
    let id = controller.selected_tab()?;
    controller
        .documents()
        .into_iter()
        .find(|doc| doc.id == id)
        .map(|doc| doc.title())
}

/// Chooses the entry that `path` names, by its title and those of its submenus, from the "+"'s menu.
pub(crate) fn choose_from_plus_menu(controller: &WindowController, path: &[&str]) -> bool {
    let mut menu = new_tab_button::menu_for(controller);
    for (n, title) in path.iter().enumerate() {
        let index = menu.indexOfItemWithTitle(&ns(title));
        let Some(item) = (index >= 0).then(|| menu.itemAtIndex(index)).flatten() else {
            return false;
        };
        if n + 1 == path.len() {
            menu.update();
            if !item.isEnabled() {
                return false;
            }
            menu.performActionForItemAtIndex(index);
            return true;
        }
        let Some(submenu) = item.submenu() else { return false };
        menu = submenu;
    }
    false
}

/// The left document's share of the tab that shows the document `id` beside another.
pub(crate) fn share_of(controller: &WindowController, id: TabId) -> Option<f64> {
    controller.tab_of_document(id)?.share()
}

/// What the badges in the tab of the document `id` say, left to right.
pub(crate) fn badges_of(controller: &WindowController, id: TabId) -> Vec<Option<(String, String)>> {
    controller
        .tab_of_document(id)
        .map(|tab| tab.badges())
        .unwrap_or_default()
}

/// Moves the divider of the tab of the document `id` to `share`, as a drag does.
pub(crate) fn drag_share_of(controller: &WindowController, id: TabId, share: f64) {
    if let Some(tab) = controller.tab_of_document(id) {
        tab.drag_share(share);
    }
}

/// The title of the format bar over the tab of the document `id`, while it shows.
pub(crate) fn format_bar_title(controller: &WindowController, id: TabId) -> Option<String> {
    controller.tab_of_document(id)?.format_bar().shown_title()
}

/// The button of the format bar over the tab of the document `id` that runs `command`.
pub(crate) fn format_bar_button(
    controller: &WindowController,
    id: TabId,
    command: crate::markdown::Command,
) -> Option<Retained<objc2_app_kit::NSButton>> {
    controller.tab_of_document(id)?.format_bar().button_of(command)
}

/// The entries of the export menu in the format bar over the tab of the document `id`, and whether it opens.
pub(crate) fn format_bar_export(controller: &WindowController, id: TabId) -> Option<(Vec<String>, bool)> {
    Some(controller.tab_of_document(id)?.format_bar().export_entries())
}

/// How far the toolbar's window slid down from the window's top, which the sidebar follows in full screen.
pub(crate) fn toolbar_slide(controller: &WindowController) -> f64 {
    controller
        .window()
        .map_or(f64::NAN, |window| super::full_screen::toolbar_slide(&window))
}

/// Whether each document, tab by tab, has unsaved changes as its tab shows them.
pub(crate) fn tab_dirty_marks(controller: &WindowController) -> Vec<bool> {
    controller.documents().iter().map(|doc| doc.is_dirty()).collect()
}

/// The note at the foot of the documents, while it shows.
pub(crate) fn notice(controller: &WindowController) -> Option<String> {
    let notice = controller.ivars().notice.borrow();
    let (note, text) = notice.as_ref()?;
    // SAFETY: Asking for the superview only reads; the note is alive as the ivar holds it.
    unsafe { note.superview() }.map(|_| text.clone())
}

/// What the self-test reads from a window.
pub(crate) struct Inspection {
    pub(crate) activity_buttons: usize,
    pub(crate) panel: Option<Panel>,
    pub(crate) panel_title: String,
    pub(crate) tabs: usize,
    pub(crate) new_tab_items: Vec<String>,
    pub(crate) sidebar_width: f64,
}

/// A press and a release of the left mouse button at `at` in `window`, queued as the window server delivers them.
fn post_click(window: &objc2_app_kit::NSWindow, at: objc2_foundation::NSPoint) {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadOnly::mtm(window));
    for kind in [
        objc2_app_kit::NSEventType::LeftMouseDown,
        objc2_app_kit::NSEventType::LeftMouseUp,
    ] {
        let event = objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            at,
            objc2_app_kit::NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        );
        if let Some(event) = event {
            app.postEvent_atStart(&event, false);
        }
    }
}

/// The panes of `controller`'s tab in front that show, each by its number with its frame and its tab bar's, and the
/// frame of the format bar while it shows, all in window coordinates.
pub(crate) fn pane_frames(
    controller: &WindowController,
) -> (
    Vec<(usize, objc2_foundation::NSRect, objc2_foundation::NSRect)>,
    Option<objc2_foundation::NSRect>,
) {
    controller
        .current_tab()
        .map(|tab| (tab.panes.frames(), tab.format_bar_frame()))
        .unwrap_or_default()
}
