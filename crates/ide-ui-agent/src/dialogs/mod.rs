//! The overlays of an agent tab for the agent's configuration: `/status`, `/export`, `/mcp` and the others the
//! CLI shows only as terminal dialogs. Each function has one overlay for every agent, built from the neutral data in
//! `ide_session::manage::model`; the agent's management in `ide_session::manage` fetches and writes, and says what it
//! can do (`manage`).

mod account;
mod apps;
mod aside;
mod commands;
mod config;
mod export;
mod features;
mod feedback;
mod goal;
mod hooks;
mod manage;
mod mcp;
mod memory;
mod permissions;
mod plugins;
mod resume;
mod review;
mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod skills;
mod status;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dispatch2::MainThreadBound;
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;
use splat_i18n::{t, tf};

use crate::dialog::frame::{Covered, Frame};
use crate::tab::AgentTab;
pub(crate) use commands::{Action as CommandAction, Route, Typed, menu, resolve, route};
pub(crate) use ide_session::manage::model;
pub use manage::remove_claude_rule;
pub(crate) use manage::{Actions, Done, actions_of};

pub(crate) use crate::dialog::Dialog;
use crate::dialog::Overlays;

pub(crate) type Open = crate::dialog::Open<AgentTab>;

impl Covered for AgentTab {
    fn holds_input(&self) -> bool {
        self.overlays.current().is_some_and(|open| open.holds_input())
    }

    fn close_overlay(&self) {
        self.overlays.close(self);
    }

    fn reveal_search(&self) {
        if let Some(open) = self.overlays.current() {
            open.frame.reveal_search();
        }
    }

    fn search_changed(&self) {
        if let Some(open) = self.overlays.current() {
            open.frame.search_changed();
        }
    }

    fn show_more(&self) {
        if let Some(open) = self.overlays.current() {
            open.frame.show_more();
        }
    }

    fn run_action(&self, tag: isize) {
        run_action(self, tag);
    }
}

/// Runs the action of the button tagged `tag` in the open overlay of `tab`.
pub(crate) fn run_action(tab: &AgentTab, tag: isize) {
    let act = tab.overlays.current().as_ref().and_then(|open| {
        let index = usize::try_from(tag).ok()?;
        open.actions.borrow().get(index).cloned()
    });
    if let Some(act) = act {
        act(tab);
    }
}

/// Calls `then` on the main thread with the tab of `open` and `value`, when `open` is still the tab's overlay.
pub(crate) fn answer<T: Send + 'static>(
    mtm: MainThreadMarker,
    open: &Open,
    then: impl FnOnce(&AgentTab, &Open, T) + 'static,
) -> impl FnOnce(T) + Send + 'static {
    let generation = open.generation.get();
    let bound = MainThreadBound::new((open.tab.clone(), then), mtm);
    move |value| {
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let (tab, then) = bound.into_inner(mtm);
            let Some(tab) = tab.upgrade() else { return };
            let open = tab.overlays.current();
            if let Some(open) = open.filter(|open| open.generation.get() == generation) {
                then(&tab, &open, value);
            }
        });
    }
}

impl Overlays<AgentTab> {
    /// Opens `dialog` over `tab` with `rest`, what was typed after its command: the instructions of a review, which
    /// starts at once, or a goal's objective, which is set at once. The overlay fills itself again without it.
    pub(crate) fn open_with(&self, tab: &AgentTab, dialog: Dialog, rest: &str) {
        self.close(tab);
        let weak = tab.identity.weak();
        let frame = Frame::new(tab.mtm, weak.clone(), dialog.title(), dialog.symbol());
        let generation = self.opened.get() + 1;
        self.opened.set(generation);
        let open = Rc::new(Open {
            dialog,
            frame,
            generation: Cell::new(generation),
            tab: weak,
            waiting: Cell::new(false),
            actions: RefCell::new(Vec::new()),
            fields: RefCell::new(Vec::new()),
        });
        open.frame.show(&tab.root());
        open.frame
            .set_asking(!tab.state.borrow().thread().pending_requests().is_empty());
        *self.open.borrow_mut() = Some(open.clone());
        self.fill(tab, &open, rest);
    }

    /// Asks the agent of `tab` for what `open` shows.
    fn fill(&self, tab: &AgentTab, open: &Open, rest: &str) {
        let backend = manage::of(tab);
        match &open.dialog {
            Dialog::Status => status::fill(tab, open, &*backend),
            Dialog::Export => export::fill(tab, open, &*backend),
            Dialog::Mcp => mcp::fill(tab, open, &*backend),
            Dialog::Permissions => permissions::fill(tab, open, &*backend),
            Dialog::Hooks => hooks::fill(tab, open, &*backend),
            Dialog::Memory => memory::fill(tab, open, &*backend),
            Dialog::Config => config::fill(tab, open, &*backend),
            Dialog::Skills => skills::fill(tab, open, &*backend),
            Dialog::Plugins => plugins::fill(tab, open, &*backend),
            Dialog::Account => account::fill(tab, open, &*backend),
            Dialog::Feedback => feedback::fill(tab, open, &*backend),
            Dialog::Aside(question) => aside::fill(tab, open, &*backend, question),
            Dialog::Resume => resume::fill(tab, open),
            Dialog::Review => review::fill(tab, open, &*backend, rest),
            Dialog::Goal => goal::fill(tab, open, &*backend, rest),
            Dialog::Apps => apps::fill(tab, open, &*backend),
            Dialog::Features => features::fill(tab, open, &*backend),
        }
    }

    /// Closes the overlay over `tab`, if one is open, and gives the keyboard focus to the composer, where its
    /// command was typed.
    pub(crate) fn close(&self, tab: &AgentTab) {
        let open = self.open.borrow_mut().take();
        if let Some(open) = open {
            open.frame.hide();
            tab.focus_composer();
        }
    }

    /// Fills the open overlay again, such as after its session started or a change was written, with its search and
    /// its place in the list kept.
    pub(crate) fn refill(&self, tab: &AgentTab) {
        let Some(open) = self.current() else {
            return;
        };
        let generation = self.opened.get() + 1;
        self.opened.set(generation);
        open.generation.set(generation);
        open.waiting.set(false);
        open.frame.keep_until_filled();
        self.fill(tab, &open, "");
    }
}

/// Runs a change through the tab's backend; the overlay loads again once it is done, or says why not.
pub(crate) fn change(tab: &AgentTab, act: impl FnOnce(&dyn manage::Manage, manage::Done<()>)) {
    let Some(open) = tab.overlays.current() else {
        return;
    };
    open.frame.set_notice(Some(t("Wird ausgeführt …")));
    let done = answer(
        tab.mtm,
        &open,
        |tab, open, result: Result<(), ide_core::explain::Explained>| match result {
            Ok(()) => tab.overlays.refill(tab),
            Err(why) => open.frame.set_problem(&why.0),
        },
    );
    act(&*manage::of(tab), Box::new(done));
}

/// Whether the overlay `open` can ask `backend` now: with its session running. Otherwise it says so and offers to
/// start the session, after which it fills itself (`session_ready`).
pub(crate) fn needs_session(tab: &AgentTab, open: &Open, backend: &dyn manage::Manage) -> bool {
    if backend.live() {
        return true;
    }
    let mtm = tab.mtm;
    open.waiting.set(true);
    // A session that opens, or waits for a sign-in, is no session to start again: its process runs.
    let starting = {
        use crate::source::Source;
        match tab.state.borrow().source() {
            Source::Starting(_) => true,
            Source::Session(driven) => driven.runs_other_path(),
            _ => false,
        }
    };
    if starting {
        open.frame.set_waiting();
        open.frame.set_notice(Some(t("Startet die Sitzung …")));
        return false;
    }
    open.frame.set_rows(&[rows::text(
        mtm,
        t("Die Sitzung läuft nicht. Starte sie, um das hier zu sehen."),
    )]);
    let start = rows::button(mtm, open, t("Sitzung starten"), |tab| {
        let idle = matches!(tab.state.borrow().source(), crate::source::Source::Idle);
        if idle {
            tab.launcher.start(tab);
        }
        tab.overlays.refill(tab);
    });
    open.frame.set_buttons(&[crate::ui::view(&start)]);
    false
}

impl AgentTab {
    /// Ends the session and starts it again, continuing its conversation, so what applies from the next start
    /// applies now; not while a turn runs.
    pub(crate) fn restart_session(&self) {
        let running = self.state.borrow().busy();
        if running {
            if let Some(open) = self.overlays.current() {
                open.frame.set_notice(Some(t("Erst wenn der Agent fertig ist.")));
            }
            return;
        }
        crate::leave::to_end(self, |tab| {
            if tab.state.borrow().busy() {
                return;
            }
            let source = tab.state.borrow_mut().end();
            source.end();
            tab.launcher.start(tab);
            tab.overlays.refill(tab);
        });
    }
}

/// The goal of `tab`'s conversation may have changed, as after a turn or when the agent tells: an open `/goal` shows
/// it anew.
pub(crate) fn goal_changed(tab: &AgentTab) {
    let showing = tab
        .overlays
        .current()
        .is_some_and(|open| open.dialog == Dialog::Goal && !open.holds_input());
    if showing {
        tab.overlays.refill(tab);
    }
}

/// Says in the open overlay of `tab` whether the agent waits for an answer in the conversation.
pub(crate) fn requests_changed(tab: &AgentTab) {
    let Some(open) = tab.overlays.current() else {
        return;
    };
    let waits = !tab.state.borrow().thread().pending_requests().is_empty();
    open.frame.set_asking(waits);
}

/// Asks for what the overlays read of the session of `tab` before they open, as a server's session answers those
/// reads from what it kept.
pub(crate) fn ask_ahead(tab: &AgentTab) {
    let backend = manage::of(tab);
    let _ = backend.live();
    let _ = backend.mcp_caps();
}

/// The session of `tab` is ready: an overlay that waited for it fills itself now.
pub(crate) fn session_ready(tab: &AgentTab) {
    let waiting = tab.overlays.current().as_ref().is_some_and(|open| open.waiting.get());
    if waiting {
        tab.overlays.refill(tab);
    }
}

/// A sign-in the agent started ended, to an MCP server or with none to its account: the workspace says how it went,
/// and an open overlay, such as `/mcp`, shows the new state.
pub(crate) fn signed_in(tab: &AgentTab, server: Option<&str>, outcome: Result<(), Option<String>>) {
    let text = sign_in_words(server.unwrap_or_else(|| tab.identity.agent().name()), outcome);
    if let Some(controller) = tab.controller() {
        ide_ui_common::workspace_host::Notices::show_notice(&controller, &text);
    }
    tab.overlays.refill(tab);
}

/// How a sign-in to `name` went, in the user's words.
fn sign_in_words(name: &str, outcome: Result<(), Option<String>>) -> String {
    match outcome {
        Ok(()) => tf("Bei {} angemeldet.", &[name]),
        Err(Some(why)) => tf("Die Anmeldung bei {} ist fehlgeschlagen: {}", &[name, &why]),
        Err(None) => tf("Die Anmeldung bei {} ist fehlgeschlagen.", &[name]),
    }
}

/// The CLI of `tab`'s agent, which shows in a terminal what this version of it shows only there; none for an agent
/// without one.
pub(crate) fn cli_of(tab: &AgentTab) -> Option<&'static str> {
    match route(tab) {
        Route::Claude => Some("claude"),
        Route::Codex => Some("codex"),
        Route::OpenCode => Some("opencode"),
        Route::Acp | Route::Own => None,
    }
}

/// Opens a terminal in the tab's folder with the agent's `cli` on the clipboard.
pub(crate) fn open_terminal(tab: &AgentTab, cli: &str) {
    let pasteboard = objc2_app_kit::NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(
        &ide_ui_common::util::ns(cli),
        ide_ui_common::constant!(objc2_app_kit::NSPasteboardTypeString),
    );
    if let Some(controller) = tab.controller() {
        crate::host::host().open_terminal(controller.id(), tab.cwd());
        let said = tf("„{}“ liegt in der Zwischenablage.", &[cli]);
        ide_ui_common::workspace_host::Notices::show_notice(&controller, &said);
    }
    tab.overlays.close(tab);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_end_of_a_sign_in_names_the_server_and_why_it_failed() {
        assert_eq!(super::sign_in_words("docs", Ok(())), "Bei docs angemeldet.");
        assert_eq!(
            super::sign_in_words("docs", Err(Some("denied".into()))),
            "Die Anmeldung bei docs ist fehlgeschlagen: denied"
        );
        assert_eq!(
            super::sign_in_words("Codex", Err(None)),
            "Die Anmeldung bei Codex ist fehlgeschlagen."
        );
    }
}
