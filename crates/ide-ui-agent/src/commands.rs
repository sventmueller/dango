//! The `/` commands of an agent tab (E146, E203): what a typed command does, which `dialogs::resolve` decides by the
//! route the tab's agent runs over, and the actions on the session that run at once.

use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_session::PathKind;
use ide_thread::{EntryKind, Lane};
use ide_ui_common::util::main_soon;
use splat_i18n::t;

use crate::acp::Agent;
use crate::dialogs::{Actions, CommandAction, Route, Typed};
use crate::tab::AgentTab;

/// The route `tab`'s agent runs over. A tab of Codex or OpenCode whose session does not run yet takes the route of
/// their own servers, which it starts where it can.
pub(crate) fn route(tab: &AgentTab) -> Route {
    let path = tab.state.borrow().source().handle().map(|handle| handle.kind());
    let served = match path {
        Some(PathKind::Codex) => Some(Route::Codex),
        Some(PathKind::OpenCode) => Some(Route::OpenCode),
        Some(PathKind::Acp) => Some(Route::Acp),
        None | Some(PathKind::Claude | PathKind::Own | PathKind::Scripted | PathKind::Replay) => None,
    };
    match (tab.identity.agent(), served) {
        (Agent::Claude, _) => Route::Claude,
        #[cfg(feature = "own-agent")]
        (Agent::Own, _) => Route::Own,
        (_, Some(route)) => route,
        (Agent::Codex, None) => Route::Codex,
        (Agent::OpenCode, None) => Route::OpenCode,
        _ => Route::Acp,
    }
}

/// What `typed` becomes in this tab.
pub(crate) fn resolve_typed(tab: &AgentTab, typed: &str) -> Typed {
    let caps = tab.state.borrow().acp_caps().cloned();
    crate::dialogs::resolve(typed, route(tab), caps.as_ref(), &tab.menus.agent_commands(tab))
}

/// Does what the typed command `typed` stands for: opens its overlay, runs its action or hands it to the agent
/// as a command, and empties the composer; false for what goes to the agent as text.
pub(crate) fn run_typed(tab: &AgentTab, typed: &str) -> bool {
    match resolve_typed(tab, typed) {
        Typed::Dialog(dialog, rest) => {
            tab.views.composer().clear();
            tab.overlays.open_with(tab, dialog, &rest);
            true
        }
        Typed::Action(action, rest) => {
            tab.views.composer().clear();
            run_command(tab, action, &rest);
            true
        }
        Typed::Command { name, text } => send_command(tab, &name, &text),
        Typed::Text => false,
    }
}

/// Hands the agent's own command `name` with `text` to the agent; false where the source has no way for
/// commands, so it goes as text.
fn send_command(tab: &AgentTab, name: &str, text: &str) -> bool {
    let done = on_main(tab, |tab, sent: Result<(), Explained>| {
        if let Err(why) = sent {
            tell(tab, &why.0);
        }
    });
    let runs = tab.state.borrow().source().send_command_then(name, text, done);
    if runs {
        tab.views.composer().clear();
    }
    runs
}

/// Runs `action` with `rest`, what was typed after its command.
pub(crate) fn run_command(tab: &AgentTab, action: CommandAction, rest: &str) {
    match action {
        CommandAction::Tasks => tab.show_work(crate::work::Part::All, None),
        CommandAction::New => open_new_session(tab),
        CommandAction::Undo => undo_last_turn(tab),
        CommandAction::Diff => {
            if let Some(controller) = tab.controller() {
                crate::host::host().show_changes(controller.id());
            }
        }
        CommandAction::Rename => rename_everywhere(tab, rest),
        CommandAction::Fork => fork(tab),
        CommandAction::Archive => {
            let question = if on_shared_codex(tab) {
                t("Sitzung archivieren? Sie verschwindet auch auf dem Handy.")
            } else {
                t("Sitzung archivieren?")
            };
            crate::dialogs::confirm_showing(tab, question, "", t("Archivieren"), |tab| {
                act(tab, |actions, done| actions.archive(done), close_own_tab);
            });
        }
        CommandAction::Delete => {
            let question = if on_shared_codex(tab) {
                t("Sitzung endgültig löschen? Sie verschwindet auch auf dem Handy.")
            } else {
                t("Sitzung endgültig löschen?")
            };
            crate::dialogs::confirm(tab, question, t("Löschen"), |tab| {
                act(tab, |actions, done| actions.delete(done), close_own_tab);
            });
        }
        CommandAction::Compact => compact(tab),
        CommandAction::Init => act(tab, |actions, done| actions.init(done), |_| {}),
        CommandAction::Plan => {
            let text = rest.to_string();
            act(tab, move |actions, done| actions.plan(&text, done), |_| {});
        }
    }
}

/// How long the tab counts a compaction the agent took without showing it yet as running (E286).
const COMPACT_SHOWS_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Asks the agent to compact, which counts as work from now on, so messages wait for it (E286).
fn compact(tab: &AgentTab) {
    tab.state.borrow_mut().set_compact_asked(true);
    tab.refresh_composer();
    tab.refresh_queue();
    let done = on_main(tab, |tab, result: Result<(), Explained>| match result {
        Ok(()) => {
            let bound = MainThreadBound::new(tab.identity.weak(), tab.mtm);
            ide_ui_common::util::main_after(COMPACT_SHOWS_WITHIN, move || {
                let Some(mtm) = ide_core::main_thread::marker() else {
                    return;
                };
                if let Some(tab) = bound.into_inner(mtm).upgrade() {
                    compact_ended(&tab);
                }
            });
        }
        Err(why) => {
            compact_ended(tab);
            tell(tab, &why.0);
        }
    });
    crate::dialogs::actions_of(tab).compact(Box::new(done));
}

/// The agent refused the compaction or did not show it: what waited for it goes out.
fn compact_ended(tab: &AgentTab) {
    tab.state.borrow_mut().set_compact_asked(false);
    tab.refresh_composer();
    tab.refresh_queue();
    crate::sending::send_queued(tab);
}

/// Runs `work` on the agent's actions; `then` once it is done, or the reason it failed as a notice.
fn act(
    tab: &AgentTab,
    work: impl FnOnce(&dyn Actions, crate::dialogs::Done<()>),
    then: impl FnOnce(&AgentTab) + 'static,
) {
    let done = on_main(tab, move |tab, result: Result<(), Explained>| match result {
        Ok(()) => then(tab),
        Err(why) => tell(tab, &why.0),
    });
    work(&*crate::dialogs::actions_of(tab), Box::new(done));
}

/// Calls `then` with the tab and the value on the main thread, while the tab is open.
fn on_main<T: Send + 'static>(
    tab: &AgentTab,
    then: impl FnOnce(&AgentTab, T) + 'static,
) -> impl FnOnce(T) + Send + 'static {
    let bound = MainThreadBound::new((tab.identity.weak(), then), tab.mtm);
    move |value| {
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let (tab, then) = bound.into_inner(mtm);
            if let Some(tab) = tab.upgrade() {
                then(&tab, value);
            }
        });
    }
}

/// Shows `text` as a notice of the tab's window.
fn tell(tab: &AgentTab, text: &str) {
    if let Some(controller) = tab.controller() {
        ide_ui_common::workspace_host::Notices::show_notice(&controller, text);
    }
}

/// Opens a new session of the tab's agent in another tab and moves the keyboard focus to its composer.
fn open_new_session(tab: &AgentTab) {
    if let Some(controller) = tab.controller()
        && let Some(tab) = crate::open_agent(&controller, tab.identity.agent().clone(), None)
    {
        tab.focus_composer();
    }
}

/// Branches the conversation off in the agent and continues the branch in a new tab.
fn fork(tab: &AgentTab) {
    let done = on_main(
        tab,
        |tab, result: Result<crate::source::Resume, Explained>| match result {
            Ok(resume) => {
                if let Some(controller) = tab.controller() {
                    crate::open_agent(&controller, tab.identity.agent().clone(), Some(resume));
                }
            }
            Err(why) => tell(tab, &why.0),
        },
    );
    crate::dialogs::actions_of(tab).fork(Box::new(done));
}

/// Names the session `name`, or what the user types when it is empty, in the tab and in the agent's store.
fn rename_everywhere(tab: &AgentTab, name: &str) {
    let name = if name.is_empty() {
        match crate::ask_text(tab.mtm, t("Sitzung umbenennen"), &tab.title()) {
            Some(name) => name,
            None => return,
        }
    } else {
        name.to_string()
    };
    tab.set_title(&name);
    act(tab, move |actions, done| actions.rename(&name, done), |_| {});
}

/// Takes the last prompt back, its conversation and code as far as the agent and the checkpoints allow (I6).
fn undo_last_turn(tab: &AgentTab) {
    if tab.state.borrow().busy() {
        return tell(tab, t("Erst wenn der Agent fertig ist."));
    }
    let thread = tab.snapshot();
    let last = thread
        .entries(&Lane::Main)
        .iter()
        .rev()
        .find(|entry| matches!(entry.kind, EntryKind::UserMessage(_)))
        .cloned();
    let Some(last) = last else { return };
    if !crate::rewind::conversation_rewindable(tab, &last) {
        return tell(tab, t("Dieser Zug lässt sich nicht zurücknehmen."));
    }
    let last = last.id.get();
    let question = t("Den letzten Zug zurücknehmen?");
    crate::dialogs::confirm(tab, question, t("Zurücknehmen"), move |tab| {
        crate::rewind_actions::rewind(tab, last, 3);
    });
}

/// Whether the session runs on Codex's shared server, which the phone reaches through Remote Control (E148).
fn on_shared_codex(tab: &AgentTab) -> bool {
    let handle = tab.state.borrow().source().handle();
    handle.is_some_and(|handle| handle.shares_remote())
}

/// Closes the tab, after its session was archived or deleted.
fn close_own_tab(tab: &AgentTab) {
    if let (Some(controller), Some(id)) = (tab.controller(), tab.tab()) {
        use ide_ui_common::workspace_host::Tabs;
        controller.close_tab(id);
    }
}
