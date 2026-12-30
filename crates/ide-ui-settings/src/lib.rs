//! The settings window (⌘,), with a page per area in its sidebar: General, Appearance, Server, Editor, Terminal, Shortcuts, CI,
//! Agents, Software Factory, the own agent, languages, with the feature `dictation` Dictation, and edit prediction. What a tab
//! shows and writes back is decided in [`model`] without AppKit (E98); what it needs of the app beyond the settings
//! file it reaches through its [`Host`] (E99). The app keeps the crate's [`State`] in its context and hands it to the
//! functions that open the window or tell it of a change.
//!
//! The modules build on each other in this order, a later one only on earlier ones:
//! - what knows neither the app nor a page: `form`, [`keys`], [`model`];
//! - `state`: what the app keeps, which knows the window only through a trait, and `host`: the app;
//! - the pages and their parts: `sync`, `writer`, `stored_rules`, `server_network` and `links` before the
//!   pages that show them, `look`, `server`, `languages` before `servers`, `editor`, `terminal`, `shortcuts`, `ci`, `orders`, `dictation`, `agents`, `agent`, `predict`;
//! - `kept`: the window with the automations and accounts of a server on another machine, apart from the settings';
//! - `general`: the General tab with the controller that holds the pages, and `window`, which builds them all;
//! - this file: what the app calls.

mod agent;
mod agents;
mod ci;
#[cfg(feature = "dictation")]
mod dictation;
mod editor;
pub mod form;
mod general;
mod host;
mod kept;
pub mod keys;
mod languages;
mod links;
mod look;
pub mod model;
mod orders;
mod predict;
#[cfg(feature = "selftest")]
pub mod probe;
mod server;
mod server_network;
mod servers;
mod shortcuts;
mod state;
mod stored_rules;
mod sync;
mod terminal;
mod window;
mod writer;

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::NSWindow;

use crate::state::{
    AGENT_TAB, AGENTS_TAB, CENTRAL_TAB, CI_TAB, Changed, EXTENSIONS_TAB, LANGUAGES_TAB, LOOK_TAB, MAC_CONTROL_TAB,
    MAC_SOURCES_TAB, PREDICTION_TAB, SERVER_TAB, Shown,
};

#[cfg(feature = "dictation")]
pub use host::DictationHost;
pub use host::{
    AgentsHost, CentralHost, CiHost, ConnectorsHost, GeneralHost, Host, KeptHost, LinksHost, MacControlHost,
    MacSourcesHost, OrdersHost, OutsidePage, PartsHost, ServerHost, Setup, ShortcutsHost, StateHost, SyncHost, Told,
    ToldPlace, install,
};
pub use languages::ask_license;
pub use look::{store_wish, wish};
pub use server_network::day_and_time;
pub use state::{OutsideAgents, State};
pub use stored_rules::remember as remember_claude_rules;

/// Brings the settings window to the front, building it the first time.
pub fn show(state: &Rc<State>, mtm: MainThreadMarker) {
    let built = state.shown();
    let shown = built.unwrap_or_else(|| {
        let shown: Rc<dyn Shown> = Rc::new(window::build(state, mtm));
        *state.shown.borrow_mut() = Some(Rc::clone(&shown));
        shown
    });
    shown.show(state);
}

/// Has an open settings window show again what `changed` names.
fn reload(state: &State, changed: Changed) {
    if let Some(shown) = state.shown() {
        shown.reload(state, changed);
    }
}

/// Changes the settings showed did not reach the disk after all; an open settings window shows what is stored again.
pub fn settings_unwritten(state: &State) {
    reload(state, Changed::Everything);
}

/// Shows the automations and accounts that `server`, one on another machine, keeps.
pub fn show_kept(state: &State, server: &str, mtm: MainThreadMarker) {
    let shown = state.kept_of(server).unwrap_or_else(|| {
        let shown = kept::window(server, mtm);
        state.kept.borrow_mut().push(Rc::clone(&shown));
        shown
    });
    shown.show();
}

/// Closes the window of `server`, which the user removed.
pub fn forget_kept(state: &State, server: &str) {
    state.kept.borrow_mut().retain(|kept| kept.server() != server);
}

pub fn show_prediction(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, PREDICTION_TAB);
}

pub fn show_look(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, LOOK_TAB);
}

pub fn show_extensions(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, EXTENSIONS_TAB);
}

pub fn show_server(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, SERVER_TAB);
}

/// Shows the page of the central workspace.
pub fn show_central(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, CENTRAL_TAB);
}

/// Shows the page of what the central workspace reads of this Mac.
pub fn show_mac_sources(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, MAC_SOURCES_TAB);
}

/// Shows the page of how agents use other apps of this Mac.
pub fn show_mac_control(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, MAC_CONTROL_TAB);
}

pub fn show_languages(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, LANGUAGES_TAB);
}

/// Shows the page of the connectors `server` keeps, none for this Mac's.
pub fn show_connectors(state: &Rc<State>, server: Option<&str>, mtm: MainThreadMarker) {
    show(state, mtm);
    if let Some(shown) = state.shown() {
        shown.show_connectors(server);
    }
}

/// Shows the models `server` asks by itself, none for this Mac's, at the end of the connectors' page.
pub fn show_models(state: &Rc<State>, server: Option<&str>, mtm: MainThreadMarker) {
    show(state, mtm);
    if let Some(shown) = state.shown() {
        shown.show_models(server);
    }
}

pub fn show_ci(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, CI_TAB);
}

pub fn show_agent(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, AGENT_TAB);
}

pub fn show_agents(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, AGENTS_TAB);
}

/// The agents changed, such as an installation that finished; the windows offer them anew and an open settings
/// window shows them again.
pub fn agents_changed(state: &State) {
    host::host().agents_changed();
    reload(state, Changed::Agents);
}

/// How the agents outside the app stand to its tools changed; an open settings window shows it.
pub fn app_tools_changed(state: &State) {
    reload(state, Changed::AppTools);
}

/// Something else changed the settings, another Mac, a menu or the sidebar; an open settings window shows the
/// General, Editor, Terminal and Shortcuts tabs' again.
pub fn settings_changed(state: &State) {
    reload(state, Changed::General);
}

/// Something else changed the CI settings; an open settings window shows them again.
pub fn ci_changed(state: &State) {
    reload(state, Changed::Ci);
}

/// How the tools of the languages stand changed; an open settings window shows it.
pub fn tools_changed(state: &State) {
    reload(state, Changed::Tools);
}

/// Shows the tab of edit prediction as the settings and the providers are now.
pub fn prediction_changed(state: &State) {
    reload(state, Changed::Prediction);
}

/// The settings window, if it was opened.
pub fn window(state: &State) -> Option<Retained<NSWindow>> {
    state.shown().map(|shown| shown.window().retain())
}

fn show_tab(state: &Rc<State>, mtm: MainThreadMarker, tab: isize) {
    show(state, mtm);
    if let Some(shown) = state.shown() {
        shown.select(tab);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
