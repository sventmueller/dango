//! The self-test's one way into the Automation module: what the panel and the tabs of a window show, as plain texts,
//! and what a user does there.

use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView, NSWindow};

use crate::draft::Kind;
use crate::state::State;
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
    state.panel_of(window).map(|panel| panel.texts()).unwrap_or_default()
}

/// Presses "Automation hinzufügen" of the window's panel.
pub fn add(state: &State, window: Workspace) {
    if let Some(panel) = state.panel_of(window) {
        panel.press_add();
    }
}

/// Opens the panel's first row titled `title`; whether there is one.
pub fn open(state: &State, window: Workspace, title: &str) -> bool {
    state.panel_of(window).is_some_and(|panel| panel.open_titled(title))
}

/// The automation tab opened last.
fn tab(state: &State) -> Option<Retained<AutomationTab>> {
    state.tabs.last()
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

/// Fills the form of that tab with `name` and `text` for work with connected services; whether it took them.
pub fn fill_connected(state: &State, name: &str, text: &str) -> bool {
    tab(state).is_some_and(|tab| tab.fill_in(Kind::Connected, name, text))
}

/// Whether that tab knows what its server has connected.
pub fn knows_services(state: &State) -> bool {
    tab(state).is_some_and(|tab| tab.knows_services())
}

/// Picks the agent of that name for the work with services of that tab; whether there is one.
pub fn pick_limited(state: &State, name: &str) -> bool {
    tab(state).is_some_and(|tab| tab.pick_limited(name))
}

/// Picks the model of that tab whose title holds `title`; whether there is one.
pub fn pick_model(state: &State, title: &str) -> bool {
    tab(state).is_some_and(|tab| tab.pick_model(title))
}

/// Opens the sheet of a new source, or of a new `step`.
pub fn add_use(state: &State, step: bool) {
    if let Some(tab) = tab(state) {
        tab.press_add_use(step);
    }
}

/// The sheet of a source or step, while it shows.
pub fn use_sheet(state: &State) -> Option<Retained<NSWindow>> {
    tab(state)?.sheet()
}

/// Gives `argument` in that sheet the value `value`; whether the action has it.
pub fn type_argument(state: &State, argument: &str, value: &str) -> bool {
    tab(state).is_some_and(|tab| tab.type_in_sheet(argument, value))
}

/// Presses the button that ends that sheet; false while it does not know the action yet.
pub fn finish_use(state: &State) -> bool {
    tab(state).is_some_and(|tab| tab.finish_sheet())
}

/// Scrolls that tab to its sources and steps, or back to the top.
pub fn scroll_to_services(state: &State, there: bool) {
    if let Some(tab) = tab(state) {
        tab.scroll_to_services(there);
    }
}

/// Shows the automation `name` of that tab and the window's panel as one that waits for the user, until they read it
/// again.
pub fn mark_waiting(state: &State, window: Workspace, name: &str) {
    if let Some(tab) = tab(state) {
        tab.mark_waiting();
    }
    if let Some(panel) = state.panel_of(window) {
        panel.mark_waiting(name);
    }
}

/// Presses "Bestätigen …" in the panel; whether something waits there.
pub fn agree(state: &State, window: Workspace) -> bool {
    state.panel_of(window).is_some_and(|panel| panel.press_agree())
}

/// Has the window's panel offer the templates.
pub fn add_from_template(state: &State, window: Workspace) {
    if let Some(panel) = state.panel_of(window) {
        panel.add_from_template();
    }
}

/// The sheet of templates, while it shows.
pub fn template_sheet(state: &State, window: Workspace) -> Option<Retained<NSWindow>> {
    state.panel_of(window)?.template_sheet()?.window()
}

/// Whether that sheet knows what the server has connected.
pub fn template_is_read(state: &State, window: Workspace) -> bool {
    let sheet = state.panel_of(window).and_then(|panel| panel.template_sheet());
    sheet.is_some_and(|sheet| sheet.is_read())
}

/// Presses "Weiter" of that sheet.
pub fn go_on_with_template(state: &State, window: Workspace) {
    if let Some(sheet) = state.panel_of(window).and_then(|panel| panel.template_sheet()) {
        sheet.go_on();
    }
}

/// Opens the sheet of a source for the template's place `place`.
pub fn pick_place(state: &State, place: usize) {
    if let Some(tab) = tab(state) {
        tab.fill_place(Some(place));
    }
}

/// Picks the connection in that sheet whose name or address holds `name`; whether there is one.
pub fn pick_connection(state: &State, name: &str) -> bool {
    tab(state).is_some_and(|tab| tab.pick_connection(name))
}

/// Picks the action `name` of the connection in that sheet; false while the sheet does not know it.
pub fn pick_action(state: &State, name: &str) -> bool {
    tab(state).is_some_and(|tab| tab.pick_action(name))
}

/// Ticks in that sheet that the run starts by what is new; false while the action cannot tell.
pub fn tick_news(state: &State) -> bool {
    tab(state).is_some_and(|tab| tab.tick_news())
}

/// Turns the switch of that tab on.
pub fn turn_on(state: &State) {
    if let Some(tab) = tab(state) {
        tab.press_on();
    }
}

/// Shows a trial in the history of that tab as if the server had run it, until the tab reads its runs again.
pub fn show_trial(state: &State) {
    if let Some(tab) = tab(state) {
        tab.show_trial();
    }
}
