//! What every pop-up menu of an agent tab needs: items that send their action to the tab, and the note that the session
//! was asked for a picked setting.

use std::time::{Duration, Instant};

use ide_ui_common::util::{item, main_after, set_target};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2_app_kit::NSMenu;

use crate::model::settings::{ANSWER_WITHIN, Setting};
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

/// An item of `menu` titled `title` that sends `action` with `tag` to `tab`.
pub(crate) fn menu_item(
    tab: &AgentTab,
    menu: &NSMenu,
    title: &str,
    action: Sel,
    tag: isize,
) -> Retained<objc2_app_kit::NSMenuItem> {
    let entry = item(tab.mtm, title, Some(action), "");
    entry.setTag(tag);
    set_target(&entry, tab.views.target());
    menu.addItem(&entry);
    entry
}

/// Notes that the session was asked to run with `wire` for `setting`, which the user's choice keeps as `keep`, and has
/// the tab show the value in effect again when the session leaves the change unanswered (E431).
pub(crate) fn asked(tab: &AgentTab, setting: Setting, wire: &str, keep: &str) {
    tab.state.borrow_mut().ask(setting, wire, keep, Instant::now());
    let back = TabRef::of(tab);
    main_after(ANSWER_WITHIN + Duration::from_millis(100), move || {
        if let Some(tab) = back.get()
            && tab.state.borrow_mut().expire_asks(Instant::now())
        {
            tab.refresh_composer();
        }
    });
}
