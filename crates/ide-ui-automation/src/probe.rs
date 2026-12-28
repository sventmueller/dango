//! The self-test's one way into the Automation module: what the panel and the tabs of a window show, as plain texts,
//! and what a user does there.

use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};

use crate::State;
use crate::host;
use crate::model::Kind;
use crate::tab::AutomationTab;

pub(crate) fn texts_in(view: &NSView) -> Vec<String> {
    let mut texts = Vec::new();
    collect(view, &mut texts);
    texts
}

fn collect(view: &NSView, texts: &mut Vec<String>) {
    if view.isHidden() {
        return;
    }
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        texts.push(field.stringValue().to_string());
    }
    for inner in view.subviews().iter() {
        collect(&inner, texts);
    }
}

/// Every text the window's panel shows.
pub fn panel_texts(state: &State, window: Workspace) -> Vec<String> {
    host::of(state, window).map(|panel| panel.texts()).unwrap_or_default()
}

/// Presses "Automation hinzufügen" of the window's panel.
pub fn add(state: &State, window: Workspace) {
    if let Some(panel) = host::of(state, window) {
        panel.press_add();
    }
}

/// Opens the panel's first row titled `title`; whether there is one.
pub fn open(state: &State, window: Workspace, title: &str) -> bool {
    host::of(state, window).is_some_and(|panel| panel.open_titled(title))
}

/// The automation tab opened last.
fn tab(state: &State) -> Option<Retained<AutomationTab>> {
    state.tabs.live().into_iter().last()
}

/// Every text the automation tab opened last shows.
pub fn tab_texts(state: &State) -> Vec<String> {
    tab(state).map(|tab| texts_in(&tab)).unwrap_or_default()
}

/// Whether that tab shows its form.
pub fn is_filled(state: &State) -> bool {
    tab(state).is_some_and(|tab| tab.is_filled())
}

/// Fills the form of that tab with `name` and `text`, for a script or a prompt; whether it took them.
pub fn fill(state: &State, script: bool, name: &str, text: &str) -> bool {
    let kind = if script { Kind::Script } else { Kind::Prompt };
    tab(state).is_some_and(|tab| tab.fill_in(kind, name, text))
}

/// Presses "Sichern" of that tab.
pub fn save(state: &State) {
    if let Some(tab) = tab(state) {
        tab.press_save();
    }
}

/// Presses "Jetzt ausführen" of that tab.
pub fn run_now(state: &State) {
    if let Some(tab) = tab(state) {
        tab.press_run();
    }
}
