//! The code actions the own agent lists and applies: a listing asks every server of the file with the diagnostics
//! published for the line, and replaces what the same agent listed before; applying one resolves its edit where the
//! server computes it only then, applies it, and runs its server command only when the agent was cleared to.

use std::sync::{Arc, Mutex};

use ide_agent_core::language::{self as agent, Cancellation, Changed, LanguageError, Reply};
use ide_core::LockRepairing;
use ide_lsp::Server;
use ide_lsp::lsp_types::{CodeAction, CodeActionOrCommand, Command, Diagnostic};
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

use super::{Inner, failed};
use crate::LspState;
use crate::held::agent_actions::{Entry, Found};
use crate::held::commands::Asked;
use crate::servers::next_id;

/// The most code actions kept for all agents together; the oldest go first.
const KEPT: usize = 256;

/// The servers' answers to one listing so far.
struct Gathered {
    actions: Vec<(Server, CodeActionOrCommand)>,
    waiting: usize,
}

/// Lists the code actions at `found` from every server of its file, for the agent of `inner`.
pub(super) fn list(
    inner: &Arc<Inner>,
    state: &LspState,
    found: Found,
    cancel: &Cancellation,
    reply: Reply<Vec<agent::CodeAction>>,
) {
    let line = found.range.start.line;
    let diagnostics: Vec<Diagnostic> = state
        .lsp_diagnostics
        .sent(&found.real)
        .iter()
        .filter(|d| d.range.start.line <= line && line <= d.range.end.line)
        .cloned()
        .collect();
    let found = Arc::new(found);
    let gathered = Arc::new(Mutex::new(Gathered {
        actions: Vec::new(),
        waiting: found.servers.len(),
    }));
    let finish = Arc::new(Mutex::new(Some((inner.clone(), found.clone(), reply))));
    for server in &found.servers {
        let (there, done, from) = (gathered.clone(), finish.clone(), server.clone());
        let answered = move |answer: Result<Vec<CodeActionOrCommand>, ide_lsp::Error>| {
            let actions = answer.unwrap_or_default().into_iter().map(|a| (from.clone(), a));
            settle(&there, &done, actions.collect());
        };
        let started = server.code_actions(&found.uri, found.range, diagnostics.clone(), None, answered);
        match started {
            Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
            Err(_) => settle(&gathered, &finish, Vec::new()),
        }
    }
}

type Finish = Mutex<Option<(Arc<Inner>, Arc<Found>, Reply<Vec<agent::CodeAction>>)>>;

/// One server answered with `actions`; once the last did, the listing is kept and answered on the main thread.
fn settle(gathered: &Mutex<Gathered>, finish: &Finish, actions: Vec<(Server, CodeActionOrCommand)>) {
    let all = {
        let mut gathered = gathered.lock_repairing("code actions for the agent", |g| g.waiting = 0);
        gathered.actions.extend(actions);
        gathered.waiting = gathered.waiting.saturating_sub(1);
        (gathered.waiting == 0).then(|| std::mem::take(&mut gathered.actions))
    };
    let Some(all) = all else { return };
    let Some((inner, found, reply)) = finish.lock_or_reset("code actions for the agent").take() else {
        return;
    };
    main_soon(move || {
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let state = inner.state.get(mtm).clone();
        reply(Ok(keep(&state, inner.owner, &found, all)));
    });
}

/// Keeps `actions`, the enabled ones with the preferred first, as what agent `owner` listed last, each with a new id.
fn keep(
    state: &LspState,
    owner: u64,
    found: &Arc<Found>,
    actions: Vec<(Server, CodeActionOrCommand)>,
) -> Vec<agent::CodeAction> {
    let preferred = |action: &CodeActionOrCommand| {
        matches!(
            action,
            CodeActionOrCommand::CodeAction(CodeAction {
                is_preferred: Some(true),
                ..
            })
        )
    };
    let (mut ordered, rest): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .filter(|(_, action)| {
            !matches!(
                action,
                CodeActionOrCommand::CodeAction(CodeAction { disabled: Some(_), .. })
            )
        })
        .partition(|(_, action)| preferred(action));
    ordered.extend(rest);
    let mut entries = state.agent_actions.entries.borrow_mut();
    entries.retain(|entry| entry.owner != owner);
    let listed = ordered
        .into_iter()
        .map(|(server, action)| {
            let id = next_id(state);
            let summary = summary(id, &action);
            entries.push(Entry {
                owner,
                id,
                server,
                found: found.clone(),
                action,
            });
            summary
        })
        .collect();
    let excess = entries.len().saturating_sub(KEPT);
    entries.drain(..excess);
    listed
}

fn summary(id: u64, action: &CodeActionOrCommand) -> agent::CodeAction {
    match action {
        CodeActionOrCommand::Command(command) => agent::CodeAction {
            id,
            title: command.title.clone(),
            kind: None,
            edits: false,
            command: Some(command.command.clone()),
        },
        CodeActionOrCommand::CodeAction(action) => agent::CodeAction {
            id,
            title: action.title.clone(),
            kind: action.kind.as_ref().map(|kind| kind.as_str().to_string()),
            edits: action.edit.is_some(),
            command: action.command.as_ref().map(|command| command.command.clone()),
        },
    }
}

/// Applies the action `id` the agent of `inner` listed, as long as its file holds the text it was offered for.
pub(super) fn apply(
    state: &LspState,
    inner: &Arc<Inner>,
    id: u64,
    run_command: bool,
    cancel: &Cancellation,
    reply: Reply<Changed>,
) {
    let entry = state
        .agent_actions
        .entries
        .borrow()
        .iter()
        .find(|entry| entry.owner == inner.owner && entry.id == id)
        .cloned();
    let Some(entry) = entry else {
        reply(Err(LanguageError::UnknownAction(id)));
        return;
    };
    if !entry.found.unchanged() {
        reply(Err(LanguageError::Stale(entry.found.real.clone())));
        return;
    }
    let ask = Ask {
        inner: inner.clone(),
        server: entry.server,
        found: entry.found,
        run_command,
        cancel: cancel.clone(),
    };
    match entry.action {
        CodeActionOrCommand::Command(command) => ask.command(Some(command), Changed::default(), reply),
        CodeActionOrCommand::CodeAction(action) if action.edit.is_none() && action.data.is_some() => {
            ask.resolve(action, reply);
        }
        CodeActionOrCommand::CodeAction(action) => {
            let asked = ask.found.asked.clone();
            ask.perform(action, asked, reply);
        }
    }
}

/// Applying one listed action.
struct Ask {
    inner: Arc<Inner>,
    server: Server,
    found: Arc<Found>,
    run_command: bool,
    cancel: Cancellation,
}

impl Ask {
    /// Asks the server for the edit of `action`, which it computes only once chosen, and performs it.
    fn resolve(self, action: CodeAction, reply: Reply<Changed>) {
        let reply = Arc::new(Mutex::new(Some(reply)));
        let (answered, unresolved) = (reply.clone(), action.clone());
        let (server, uri, cancel) = (self.server.clone(), self.found.uri.clone(), self.cancel.clone());
        let ask = Arc::new(Mutex::new(Some(self)));
        let later = ask.clone();
        let now = Asked::now();
        let started = server.resolve_code_action(&uri, action, move |answer| {
            let (Some(reply), Some(ask)) = (super::take(&answered), super::take(&later)) else {
                return;
            };
            main_soon(move || {
                if MainThreadMarker::new().is_none() {
                    return;
                }
                match answer {
                    Ok(action) => ask.perform(action, now, reply),
                    Err(error) => reply(Err(failed(&error))),
                }
            });
        });
        match started {
            Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
            Err(ide_lsp::Error::Unsupported(_)) => {
                if let (Some(reply), Some(ask)) = (super::take(&reply), super::take(&ask)) {
                    main_soon(move || {
                        if MainThreadMarker::new().is_some() {
                            let asked = ask.found.asked.clone();
                            ask.perform(unresolved, asked, reply);
                        }
                    });
                }
            }
            Err(error) => {
                if let Some(reply) = super::take(&reply) {
                    reply(Err(failed(&error)));
                }
            }
        }
    }

    /// Applies the edit of `action`, which the server was `asked` for, then runs its command; on the main thread.
    fn perform(self, action: CodeAction, asked: Asked, reply: Reply<Changed>) {
        if self.cancel.is_cancelled() {
            reply(Err(LanguageError::Cancelled));
            return;
        }
        let Some(edit) = action.edit else {
            self.command(action.command, Changed::default(), reply);
            return;
        };
        let (inner, found) = (self.inner.clone(), self.found.clone());
        let command = action.command;
        super::apply(&inner, &found, &edit, asked, move |applied| match applied {
            Ok(changed) => self.command(command, changed, reply),
            Err(error) => reply(Err(error)),
        });
    }

    /// Runs `command` after the edit that `changed` tells of, if the agent was cleared to.
    fn command(self, command: Option<Command>, changed: Changed, reply: Reply<Changed>) {
        let Some(command) = command else {
            reply(Ok(changed));
            return;
        };
        if !self.run_command {
            reply(Ok(Changed {
                skipped: Some(command.command),
                ..changed
            }));
            return;
        }
        // The turn may have ended while the edit was applied, and no cancel reaches a command not yet started.
        if self.cancel.is_cancelled() {
            reply(Err(LanguageError::Cancelled));
            return;
        }
        let reply = Arc::new(Mutex::new(Some(reply)));
        let answered = reply.clone();
        let name = command.command.clone();
        let arguments = command.arguments.unwrap_or_default();
        let running =
            MainThreadMarker::new().map(|mtm| crate::edits::command_sent(self.inner.state.get(mtm), &self.server));
        let started = self.server.execute_command(&command.command, arguments, move |answer| {
            if let Some(running) = running {
                crate::edits::command_over(running);
            }
            if let Some(reply) = super::take(&answered) {
                reply(
                    answer
                        .map(|_| Changed {
                            ran: Some(name),
                            ..changed
                        })
                        .map_err(|e| failed(&e)),
                );
            }
        });
        match started {
            Ok(ticket) => self.cancel.on_cancel(move || ticket.cancel()),
            Err(error) => {
                if let Some(reply) = super::take(&reply) {
                    reply(Err(failed(&error)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
