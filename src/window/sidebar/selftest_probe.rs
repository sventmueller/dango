//! What the self-test reads from and does with the parts of `sidebar.rs`, kept out of its production code.

use super::*;

/// The context menu of `panel`'s symbol in the activity bar.
pub(crate) fn activity_menu(controller: &WindowController, panel: Panel) -> Option<Retained<objc2_app_kit::NSMenu>> {
    controller.ivars().sidebar.activity.borrow().as_ref()?.menu_of(panel)
}

/// The panels whose symbol the activity bar shows.
pub(crate) fn shown_symbols(controller: &WindowController) -> Vec<Panel> {
    controller
        .ivars()
        .sidebar
        .activity
        .borrow()
        .as_ref()
        .map(ActivityBar::shown)
        .unwrap_or_default()
}

/// Whether the activity bar shows the line under the workspaces' symbol.
pub(crate) fn workspaces_rule_shown(controller: &WindowController) -> bool {
    controller
        .ivars()
        .sidebar
        .activity
        .borrow()
        .as_ref()
        .is_some_and(ActivityBar::rule_shown)
}

/// How many symbols the activity bar has.
pub(crate) fn activity_button_count(controller: &WindowController) -> usize {
    controller
        .ivars()
        .sidebar
        .activity
        .borrow()
        .as_ref()
        .map_or(0, ActivityBar::button_count)
}

/// The title of the panel that shows.
pub(crate) fn panel_title(controller: &WindowController) -> String {
    controller
        .ivars()
        .sidebar
        .panels
        .borrow()
        .as_ref()
        .map(Panels::title)
        .unwrap_or_default()
}

/// The tooltip of `panel`'s symbol, with the marks that show on any symbol.
pub(crate) fn symbol_tip(controller: &WindowController, panel: Panel) -> (Option<String>, usize) {
    let activity = controller.ivars().sidebar.activity.borrow();
    activity.as_ref().map_or((None, 0), |a| (a.tip(panel), a.marks()))
}

/// The number of changes beside the Git symbol while it shows.
pub(crate) fn git_symbol_count(controller: &WindowController) -> Option<String> {
    controller.ivars().sidebar.activity.borrow().as_ref()?.git_count()
}

/// The window the sidebar is in now.
pub(crate) fn sidebar_window(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSWindow>> {
    controller.ivars().sidebar.view.borrow().as_ref()?.window()
}

/// Gives the sidebar `width`, as a drag of its edge does.
pub(crate) fn set_sidebar_width(controller: &WindowController, width: f64) {
    controller
        .ivars()
        .sidebar
        .panel_width
        .set((width - activity_width()).clamp(PANEL_MIN_WIDTH, PANEL_MAX_WIDTH));
    if let Some(tab) = controller.current_tab() {
        controller.sidebar().fit(&tab, tab.sidebar_collapsed());
    }
}

/// The page of `panel`, in the sidebar or left out of it while another panel shows.
pub(crate) fn panel_page(controller: &WindowController, panel: Panel) -> Option<Retained<NSView>> {
    controller.ivars().sidebar.panels.borrow().as_ref()?.page_of(panel)
}

/// Whether the shown panel's title row shows, and the texts and buttons of its page.
pub(crate) fn panel_seen(controller: &WindowController) -> Option<(bool, Vec<String>)> {
    controller.ivars().sidebar.panels.borrow().as_ref().map(Panels::seen)
}

/// The shown panel's title and the geometry of its title row.
pub(crate) fn panel_title_row(
    controller: &WindowController,
) -> Option<(String, crate::window::panels::selftest_probe::TitleRow)> {
    let panels = controller.ivars().sidebar.panels.borrow();
    let panels = panels.as_ref()?;
    Some((panels.title(), panels.title_row()))
}

/// In window coordinates, y up: the top of the tab bar, of the sidebar's safe area, and of the activity bar.
pub(crate) fn sidebar_top(controller: &WindowController) -> (f64, f64, f64) {
    fn tab_bar(view: &NSView) -> Option<Retained<NSView>> {
        if view.class().name().to_bytes() == b"NSTabBar" {
            return Some(objc2::Message::retain(view));
        }
        view.subviews().iter().find_map(|child| tab_bar(&child))
    }
    let top = |view: &NSView, rect: objc2_foundation::NSRect| {
        let rect = view.convertRect_toView(rect, None);
        rect.origin.y + rect.size.height
    };
    let window = controller.window();
    // SAFETY: Asking for the superview only reads; the frame view holds the content view while the window shows.
    let frame = window
        .as_ref()
        .and_then(|w| w.contentView())
        .and_then(|v| unsafe { v.superview() });
    let tabs = frame
        .and_then(|f| tab_bar(&f))
        .map_or(f64::NAN, |bar| top(&bar, bar.bounds()));
    let sidebar = controller.ivars().sidebar.view.borrow();
    let (safe, activity) = sidebar.as_ref().map_or((f64::NAN, f64::NAN), |sidebar| {
        sidebar.layoutSubtreeIfNeeded();
        let safe = top(sidebar, sidebar.safeAreaLayoutGuide().frame());
        let activity = controller.ivars().sidebar.activity.borrow();
        (
            safe,
            activity.as_ref().map_or(f64::NAN, |a| top(a.view(), a.view().bounds())),
        )
    });
    (tabs, safe, activity)
}

/// Lays the sidebar out below a toolbar that reaches `toolbar` down from its top, as one in full screen does.
pub(crate) fn push_sidebar_below_toolbar(controller: &WindowController, toolbar: f64) {
    controller.sidebar().keep_below_toolbar(toolbar);
    if let Some(sidebar) = controller.ivars().sidebar.view.borrow().as_ref() {
        sidebar.layoutSubtreeIfNeeded();
    }
}

/// The button of the files panel's header that sends `action`.
pub(crate) fn files_header_button(
    controller: &WindowController,
    action: objc2::runtime::Sel,
) -> Option<Retained<objc2_app_kit::NSButton>> {
    fn find(view: &NSView, action: objc2::runtime::Sel) -> Option<Retained<objc2_app_kit::NSButton>> {
        if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>()
            && button.action() == Some(action)
        {
            return Some(objc2::Message::retain(button));
        }
        view.subviews().iter().find_map(|child| find(&child, action))
    }
    let panels = controller.ivars().sidebar.panels.borrow();
    find(panels.as_ref()?.view(), action)
}

/// The panels whose symbol can be clicked in `controller`'s window, which a remote workspace limits (E215).
pub(crate) fn enabled_symbols(controller: &WindowController) -> Vec<Panel> {
    controller
        .ivars()
        .sidebar
        .activity
        .borrow()
        .as_ref()
        .map(ActivityBar::enabled)
        .unwrap_or_default()
}
