//! The settings window (⌘,), with a tab per area in its toolbar: General, Terminal, CI, Agents, Software Factory, the
//! own agent, language servers, with the feature `dictation` Dictation, and edit prediction. What a tab shows and
//! writes back is decided in [`model`] without AppKit (E98); what it needs of the app beyond the settings file it
//! reaches through its [`Host`] (E99). The app keeps the crate's [`State`] in its context and hands it to the
//! functions that open the window or tell it of a change.

mod agent;
mod agents;
mod ci;
mod commit_message;
#[cfg(feature = "dictation")]
mod dictation;
mod editor;
mod form;
mod general;
mod host;
mod list_bar;
pub mod model;
mod orders;
mod predict;
mod servers;
mod stored_rules;
mod sync;
mod terminal;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext, NSTabViewController, NSWindow, NSWorkspace};

use crate::general::SettingsController;

#[cfg(feature = "dictation")]
pub use host::DictationHost;
pub use host::{AgentsHost, CiHost, GeneralHost, Host, OrdersHost, StateHost, SyncHost, install};
pub use predict::prediction_changed;
pub use stored_rules::remember as remember_claude_rules;

/// Where the CI tab sits in the toolbar.
const CI_TAB: isize = 2;
/// Where the Agents tab sits in the toolbar.
const AGENTS_TAB: isize = 3;
/// Where the own agent's tab sits in the toolbar.
const AGENT_TAB: isize = 5;
/// Where the dictation tab sits in the toolbar.
#[cfg(feature = "dictation")]
const DICTATION_TAB: isize = 7;
/// Where the tab of edit prediction sits in the toolbar: the last.
const PREDICTION_TAB: isize = if cfg!(feature = "dictation") { 8 } else { 7 };

/// The settings window and the parts of it on view.
#[derive(Default)]
pub struct State {
    settings_window: SettingsWindow,
    agent_registry: agents::AgentRegistryWindow,
    commit_message_settings: commit_message::CommitMessageShown,
    editor_settings: editor::EditorSettingsShown,
    prediction: predict::PredictionShown,
    /// The object the sync's switch in the General tab sends its actions to.
    sync_target: RefCell<Option<Retained<objc2::runtime::NSObject>>>,
}

/// The settings window while it exists, with its controller.
#[derive(Default)]
struct SettingsWindow {
    window: RefCell<Option<(Retained<NSWindow>, Retained<SettingsController>)>>,
}

/// Brings the settings window to the front, building it the first time.
pub fn show(state: &Rc<State>, mtm: MainThreadMarker) {
    {
        let mut cell = state.settings_window.window.borrow_mut();
        let (window, controller) = cell.get_or_insert_with(|| window::build(state, mtm));
        controller.reload();
        controller.ivars().terminal.reload();
        controller.ivars().ci.reload();
        controller.ivars().agents.reload(state);
        controller.ivars().orders.reload();
        controller.ivars().agent.reload();
        controller.ivars().servers.reload();
        #[cfg(feature = "dictation")]
        controller.ivars().dictation.reload();
        editor::reload(state);
        window.makeKeyAndOrderFront(None);
    }
    fit(state, AGENTS_TAB);
    #[cfg(feature = "dictation")]
    fit(state, DICTATION_TAB);
}

/// Brings the settings window to the front on the tab of edit prediction.
pub fn show_prediction(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, PREDICTION_TAB);
}

/// Brings the settings window to the front on its CI tab.
pub fn show_ci(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, CI_TAB);
}

/// Brings the settings window to the front on its own agent's tab.
pub fn show_agent(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, AGENT_TAB);
}

/// Brings the settings window to the front on its Agents tab.
pub fn show_agents(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, AGENTS_TAB);
}

/// The agents changed, such as an installation that finished; the windows offer them anew and an open settings
/// window shows them again.
pub fn agents_changed(state: &State) {
    host::host().agents_changed();
    if let Some(agents) = agents_tab_now(state) {
        agents.reload(state);
        fit(state, AGENTS_TAB);
    }
}

/// Something else changed the settings, another Mac, a menu or the sidebar; an open settings window shows the General
/// tab's again.
pub fn settings_changed(state: &State) {
    if let Some((_, controller)) = state.settings_window.window.borrow().as_ref() {
        controller.reload();
        editor::reload(state);
    }
}

/// Something else changed the CI settings; an open settings window shows them again.
pub fn ci_changed(state: &State) {
    if let Some((_, controller)) = state.settings_window.window.borrow().as_ref() {
        controller.ivars().ci.reload();
    }
}

/// The settings window, if it was opened.
pub fn window(state: &State) -> Option<Retained<NSWindow>> {
    state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(window, _)| window.clone())
}

/// Where the built-in languages' servers are, as a survey found them; an open settings window shows it.
fn servers_found(lines: Vec<(String, String)>) {
    if let Some(servers) = servers_tab(&host::host().state()) {
        servers.found(lines);
    }
}

/// The language servers tab of the settings window, once it was built.
fn servers_tab(state: &State) -> Option<Retained<servers::ServersSettings>> {
    state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| controller.ivars().servers.clone())
}

/// Sizes the tab at `tab` to what it shows now, and the window with it while that tab is open; does nothing while
/// the window is being built or shown, which measures every tab anyway.
fn fit(state: &State, tab: isize) {
    let Ok(cell) = state.settings_window.window.try_borrow() else {
        return;
    };
    let Some((window, _)) = cell.as_ref() else { return };
    let Some(tabs) = window
        .contentViewController()
        .and_then(|c| c.downcast::<NSTabViewController>().ok())
    else {
        return;
    };
    let page = usize::try_from(tab)
        .ok()
        .and_then(|n| tabs.tabViewItems().iter().nth(n))
        .and_then(|item| item.viewController(window.mtm()));
    let Some(page) = page else { return };
    let size = page.view().fittingSize();
    page.setPreferredContentSize(size);
    let Some(content) = window.contentView() else { return };
    let now = content.frame().size;
    if tabs.selectedTabViewItemIndex() != tab || (now.width == size.width && now.height == size.height) {
        return;
    }
    let mut frame = window.frame();
    frame.size.width += size.width - now.width;
    frame.size.height += size.height - now.height;
    frame.origin.y -= size.height - now.height;
    if !window.isVisible() || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
        window.setFrame_display(frame, true);
        return;
    }
    // AppKit's own resize takes longer with the distance; the app's animations stay within 150 ms.
    let window = window.clone();
    NSAnimationContext::runAnimationGroup(&block2::RcBlock::new(
        move |context: std::ptr::NonNull<NSAnimationContext>| {
            ide_ui_common::util::guarded((), || {
                // SAFETY: AppKit hands the block the group's context, alive while the block runs.
                unsafe { context.as_ref() }.setDuration(0.15);
                window.animator().setFrame_display(frame, true);
            })
        },
    ));
}

/// The Agents tab of the settings window, once it was built.
fn agents_tab_now(state: &State) -> Option<Retained<agents::AgentsSettings>> {
    state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| controller.ivars().agents.clone())
}

/// Brings the settings window to the front on the tab at `tab`.
fn show_tab(state: &Rc<State>, mtm: MainThreadMarker, tab: isize) {
    show(state, mtm);
    let tabs = state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .and_then(|(window, _)| window.contentViewController())
        .and_then(|c| c.downcast::<NSTabViewController>().ok());
    if let Some(tabs) = tabs {
        tabs.setSelectedTabViewItemIndex(tab);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
