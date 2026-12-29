//! What the self-test reads from and does with a window, through the code its controls run.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSView};
use splat_i18n::t;

use super::{Panel, TabId, WindowController, new_tab_button, tabs};
use crate::util::ns;

pub(crate) use super::account_menu::selftest_probe::*;
pub(crate) use super::activity_bar::choosable as choosable_panels;
pub(crate) use super::commands::tabs::close_tab_or_front;
pub(crate) use super::documents::selftest_probe::*;
pub(crate) use super::folder::selftest_probe::*;
pub(crate) use super::inspector::selftest_probe::*;
pub(crate) use super::new_tab_button::selftest_probe::*;
pub(crate) use super::panels::selftest_probe::*;
pub(crate) use super::registry::selftest_probe::*;
pub(crate) use super::search::Toggle as SearchToggle;
pub(crate) use super::search::selftest_probe::selftest as search;
pub(crate) use super::sidebar::selftest_probe::*;
pub(crate) use super::sidebar::{ACTIVITY_WIDTH, PANEL_DEFAULT_WIDTH, SIDEBAR_RAISE};
pub(crate) use super::stale_press::selftest_probe::*;
pub(crate) use super::tabs::selftest_probe::*;
pub(crate) use super::ticks::Reading as TickReading;
pub(crate) use super::toolbar::selftest_probe::*;
pub(crate) use super::welcome::selftest_probe::*;
pub(crate) use super::workspaces::selftest_probe::*;

/// What `read` says of each window tab of `controller`, in the order of the tab bar.
fn of_each_tab<T>(controller: &WindowController, read: impl Fn(&tabs::TabWindow) -> T) -> Vec<T> {
    controller.tabs().ordered().iter().map(|tab| read(tab)).collect()
}

/// Where each window tab's window of `controller` stands, in the order of the tab bar.
pub(crate) fn tab_frames(controller: &WindowController) -> Vec<objc2_foundation::NSRect> {
    of_each_tab(controller, |tab| tab.window().frame())
}

/// Moves the window of `controller`'s tab in front by `by` points right and down, as dragging its title bar does;
/// the other tabs' windows follow only once they come to the front.
pub(crate) fn move_front_tab(controller: &WindowController, by: f64) {
    if let Some(tab) = controller.tabs().current() {
        let mut frame = tab.window().frame();
        frame.origin.x += by;
        frame.origin.y -= by;
        tab.window().setFrame_display(frame, false);
    }
}

/// The kind and the view of each tab of `controller`, in the order of the tab bar.
pub(crate) fn tab_views(controller: &WindowController) -> Vec<(super::TabKind, Retained<NSView>)> {
    controller
        .tabs()
        .documents()
        .iter()
        .map(|document| (document.kind, document.view.clone()))
        .collect()
}

/// "Alle Fenster zusammenführen" as the window menu sends it to `controller`.
pub(crate) fn merge_all_windows(controller: &WindowController) {
    controller.tabs().merge();
}

/// The status the document `id` has for the dot of its window tab.
pub(crate) fn tab_status(
    controller: &WindowController,
    id: TabId,
) -> Option<ide_ui_common::workspace_host::AgentStatus> {
    Some(controller.tabs().holding(id)?.document(id)?.status())
}

/// The progress ring the window tab of the document `id` shows beside its title.
pub(crate) fn tab_ring(
    controller: &WindowController,
    id: TabId,
) -> Option<ide_window_model::terminals::progress::Ring> {
    controller.tabs().holding(id)?.shown_ring()
}

/// The agents the menu of new tabs lists under "In eigenem Worktree".
pub(crate) fn worktree_menu_titles(controller: &WindowController) -> Vec<String> {
    menu_titles(&new_tab_menu(controller), &[t("In eigenem Worktree")])
}

pub(crate) fn inspect(controller: &WindowController) -> Inspection {
    Inspection {
        activity_buttons: activity_button_count(controller),
        panel: controller.sidebar().shown_panel(),
        panel_title: panel_title(controller),
        tabs: tab_count(controller),
        new_tab_items: menu_titles(&new_tab_menu(controller), &[]),
        sidebar_width: controller.tabs().current().map_or(0.0, |tab| tab.sidebar_width()),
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
    controller.tabs().documents().len()
}

/// The view of the document commands act on.
pub(crate) fn selected_view(controller: &WindowController) -> Option<Retained<NSView>> {
    controller.tabs().current()?.focused().map(|doc| doc.view.clone())
}

/// The titles of all documents, tab by tab.
pub(crate) fn tab_titles(controller: &WindowController) -> Vec<String> {
    controller.tabs().documents().iter().map(|doc| doc.title()).collect()
}

/// What the document in front of `controller`'s window is.
pub(crate) fn kind_in_front(controller: &WindowController) -> Option<ide_ui_common::workspace_host::TabKind> {
    controller.tabs().current()?.focused().map(|document| document.kind)
}

/// What the document in front of `controller`'s window shows.
pub(crate) fn view_in_front(controller: &WindowController) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
    let focused = controller.tabs().current()?.focused()?;
    Some(focused.view.clone())
}

/// The titles of each window tab's documents, in the order of the tab bar.
pub(crate) fn window_tabs(controller: &WindowController) -> Vec<Vec<String>> {
    of_each_tab(controller, |tab| {
        tab.documents().iter().map(|doc| doc.title()).collect()
    })
}

pub(crate) fn window_tab_ids(controller: &WindowController) -> Vec<Vec<TabId>> {
    of_each_tab(controller, |tab| tab.documents().iter().map(|doc| doc.id).collect())
}

/// What each native tab says: its title, its tooltip and whether it shows unsaved changes.
pub(crate) fn native_tabs(controller: &WindowController) -> Vec<(String, String, bool)> {
    of_each_tab(controller, |tab| {
        let native = tab.window().tab();
        (
            native.title().to_string(),
            native.toolTip().to_string(),
            tab.window().isDocumentEdited(),
        )
    })
}

/// Whether each tab, in the order of the tab bar, shows an icon before its title.
pub(crate) fn tab_icons(controller: &WindowController) -> Vec<bool> {
    of_each_tab(controller, |tab| {
        tab.window()
            .tab()
            .attributedTitle()
            .is_some_and(|title| title.string().to_string().starts_with('\u{fffc}'))
    })
}

/// The left document's share of each window tab that shows two.
pub(crate) fn tab_shares(controller: &WindowController) -> Vec<Option<f64>> {
    of_each_tab(controller, |tab| tab.share())
}

/// Whether each tab, in the order of the tab bar, shows the picture of the sidebar in its place.
pub(crate) fn sidebar_pictures(controller: &WindowController) -> Vec<bool> {
    of_each_tab(controller, |tab| tab.shows_picture())
}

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
    controller.tabs().select_relative(true);
}

/// The titles the tab bar of `controller`'s window shows from left to right, without their icons; AppKit can leave them
/// in another order than the windows of the tab group.
pub(crate) fn tab_bar_titles(controller: &WindowController) -> Vec<String> {
    fn buttons(view: &NSView, into: &mut Vec<(f64, String)>) {
        if view.class().name().to_bytes().ends_with(b"NSTabButton") {
            let title = view.accessibilityTitle().map(|title| title.to_string());
            let at = view.convertRect_toView(view.bounds(), None).origin.x;
            into.push((at, title.unwrap_or_default()));
        }
        for child in view.subviews() {
            buttons(&child, into);
        }
    }
    let Some(window) = controller.window() else {
        return Vec::new();
    };
    let mut shown = Vec::new();
    // SAFETY: Asking for the superview only reads; the frame view holds the content view while the window shows.
    if let Some(frame) = window.contentView().and_then(|content| unsafe { content.superview() }) {
        buttons(&frame, &mut shown);
    }
    shown.sort_by(|a, b| a.0.total_cmp(&b.0));
    let text = |title: String| title.trim_start_matches(['\u{fffc}', '\u{2002}']).to_owned();
    shown.into_iter().map(|(_, title)| text(title)).collect()
}

/// Moves the window tab in front to place `index` of its tab bar, as dragging its tab there does.
pub(crate) fn move_front_tab_to(controller: &WindowController, index: usize) {
    let Some(tab) = controller.tabs().current() else { return };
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
    if let Some(tab) = controller.tabs().holding(id) {
        tab.set_share(share);
    }
}

/// What the actions marked since the last reading came to.
pub(crate) fn take_ticks(controller: &WindowController) -> TickReading {
    controller.ivars().ticks.take()
}

/// The menu of new tabs, filled as when the "+" opens it.
pub(crate) fn new_tab_menu(controller: &WindowController) -> Retained<objc2_app_kit::NSMenu> {
    let choices = super::agent_choices::for_window(controller);
    let menu = tabs::new_tab_menu(controller.mtm(), &choices, controller.folder().project().is_some());
    tabs::fill_new_tab_menu(controller, &menu);
    menu
}

/// Makes the menu of new tabs only recorded from now on, never shown, so the controller-test can ask for it.
pub(crate) fn record_new_tab_menu(controller: &WindowController) {
    record_only(controller.context().new_tab_menu());
}

/// Whether the menu of new tabs was asked for since the last call, and whether below the "+".
pub(crate) fn new_tab_menu_recorded(controller: &WindowController) -> Option<bool> {
    take_recorded(controller.context().new_tab_menu())
}

/// Moves the keyboard focus to the other document of the tab in front, as the menu command does.
pub(crate) fn focus_next_panel(controller: &WindowController) {
    if let Some(tab) = controller.tabs().current() {
        tab.focus_next_pane();
    }
}

/// The title of each document, tab by tab, whether it is the preview document, and the tooltip of its tab.
pub(crate) fn tab_previews(controller: &WindowController) -> Vec<(String, bool, String)> {
    controller
        .tabs()
        .ordered()
        .iter()
        .flat_map(|tab| {
            let tip = tab.window().tab().toolTip().to_string();
            tab.documents()
                .into_iter()
                .map(move |doc| (doc.title(), doc.is_preview(), tip.clone()))
        })
        .collect()
}

pub(crate) fn file_tree_outline(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSOutlineView>> {
    file_tree_view(controller)
}

/// The size of the text of the title of the native tab in front.
pub(crate) fn tab_title_points(controller: &WindowController) -> f64 {
    let Some(title) = controller
        .tabs()
        .current()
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
    controller.tabs().holding(id).map(|tab| tab.sidebar_range())
}

/// Moves the sidebar's edge in the window tab in front to `width`, as a drag of it does, and gives the width the
/// sidebar took and the narrowest it may take.
pub(crate) fn drag_sidebar(controller: &WindowController, width: f64) -> Option<(f64, f64)> {
    controller
        .tabs()
        .current()
        .map(|tab| (tab.drag_sidebar(width), tab.sidebar_range().0))
}

/// Folds the sidebar away or back, as ⌃⌘S does.
pub(crate) fn toggle_sidebar(controller: &WindowController) {
    if let Some(tab) = controller.tabs().current() {
        tab.toggle_sidebar();
    }
}

pub(crate) fn sidebar_folded(controller: &WindowController) -> bool {
    controller.tabs().current().is_some_and(|tab| tab.sidebar_collapsed())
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

pub(crate) fn front_title(controller: &WindowController) -> Option<String> {
    let id = controller.tabs().selected()?;
    controller
        .tabs()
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
    controller.tabs().holding(id)?.share()
}

/// What the badges in the tab of the document `id` say, left to right.
pub(crate) fn badges_of(controller: &WindowController, id: TabId) -> Vec<Option<(String, String)>> {
    (controller.tabs().holding(id)).map_or_else(Vec::new, |tab| tab.badges())
}

/// Moves the divider of the tab of the document `id` to `share`, as a drag does.
pub(crate) fn drag_share_of(controller: &WindowController, id: TabId, share: f64) {
    if let Some(tab) = controller.tabs().holding(id) {
        tab.drag_share(share);
    }
}

/// The title of the format bar over the tab of the document `id`, while it shows.
pub(crate) fn format_bar_title(controller: &WindowController, id: TabId) -> Option<String> {
    ide_ui_editor::probe::markdown::bar_title(controller.tabs().holding(id)?.format_bar())
}

/// Clicks the button of the format bar over the tab of the document `id` that runs `command`; whether it shows one.
pub(crate) fn press_format_bar_button(
    controller: &WindowController,
    id: TabId,
    command: crate::markdown::Command,
) -> bool {
    controller
        .tabs()
        .holding(id)
        .is_some_and(|tab| ide_ui_editor::probe::markdown::press_bar_button(tab.format_bar(), command))
}

/// The entries of the export menu in the format bar over the tab of the document `id`, and whether it opens.
pub(crate) fn format_bar_export(controller: &WindowController, id: TabId) -> Option<(Vec<String>, bool)> {
    Some(ide_ui_editor::probe::markdown::bar_export(
        controller.tabs().holding(id)?.format_bar(),
    ))
}

/// How far the toolbar's window slid down from the window's top, which the sidebar follows in full screen.
pub(crate) fn toolbar_slide(controller: &WindowController) -> f64 {
    controller
        .window()
        .map_or(f64::NAN, |window| super::full_screen::toolbar_slide(&window))
}

/// Whether each document, tab by tab, has unsaved changes as its tab shows them.
pub(crate) fn tab_dirty_marks(controller: &WindowController) -> Vec<bool> {
    controller.tabs().documents().iter().map(|doc| doc.is_dirty()).collect()
}

/// The note at the foot of the documents, while it shows.
pub(crate) fn notice(controller: &WindowController) -> Option<String> {
    controller.ivars().notice.shown()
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
        .tabs()
        .current()
        .map(|tab| (tab.panes.frames(), tab.format_bar_frame()))
        .unwrap_or_default()
}
