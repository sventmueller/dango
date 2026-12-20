//! The iPhone's commands for this server, mapped onto the hub: lines and Ctrl-C for its terminals, prompts, stops and
//! answers for its agent sessions, the last lines of a terminal as a detail, and new threads and terminals in a
//! workspace no client has open (`open`); orders go to the server app's factory (`orders`). While no client shows an
//! agent session, the server also switches its model (`settings`) and its mode (`modes`) and reads and restores its
//! checkpoints (`changes`).
//! A workspace's Git (`git`), files (`files`) and CI (`ci`) the server reads and changes itself while no client has the workspace open; what only a
//! Mac client can do goes to the client that has the workspace or tab open, without one it is refused with a reason.

use std::time::SystemTime;

use ide_companion::{Action, Detail, TAIL_BYTES, TERMINAL_LINES, TextTail, Want};
use ide_core::actor::Actor;
use ide_session::{Command, Prompt, Reply as SessionReply};
use ide_thread::{Attachment, Thread};
use ide_wire::refusal;
use splat_i18n::t;

use super::once::CLOCKS_MS;
use super::snapshot::client_target;
use super::state::{self, Agent, Ids};
use super::view::{self, Given};
use crate::bridge::Identity;
use crate::hub::Hub;

/// How a command ended, which its receipt tells the iPhone.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Handled {
    /// Carried out.
    Done,
    /// Carried out, with what it fetched.
    Detail(Detail),
    /// Carried out, with what it fetched and the file that goes with it as its asset (E264).
    DetailAsset(Detail, std::path::PathBuf),
    /// Not carried out, with why in one sentence.
    Refused(String),
    /// Maybe carried out, with why that is open; the receipt is a refusal marked unclear, so the iPhone sends the
    /// command again only under its id (E412).
    Unclear(String),
    /// Nothing to answer, as for what only says which sessions an iPhone shows.
    Silent,
    /// Not carried out for a passing reason, as the server could not keep a prompt; the receipt is a refusal, and the
    /// command's id is not kept, so it may come again under it.
    NotRun(String),
    /// For the Mac client of hub connection `connection`, with the action readdressed to its ids.
    Forward { connection: u64, action: Action },
}

/// Whose action the server carries out, and under which id.
pub(crate) struct By<'a> {
    /// The id of the iPhone's command, under which a new thread or terminal opens once and a prompt is kept.
    pub(crate) key: Option<&'a str>,
    pub(crate) actor: Actor,
    /// When the iPhone sent it, in milliseconds since 1970, where that is known.
    pub(crate) sent: Option<f64>,
}

pub(crate) fn refused(why: &str) -> Handled {
    Handled::Refused(why.to_owned())
}

fn gone() -> Handled {
    refused(t("Die Sitzung gibt es auf dem Server nicht mehr."))
}

/// The answer to a command whose outcome is unknown, as when the agent's answer did not come in time; the command may
/// have taken effect, so the session is not called gone (E410).
pub(crate) fn unknown() -> Handled {
    Handled::Unclear(t("Ob der Befehl ausgeführt wurde, ist unklar.").to_owned())
}

/// The answer to a prompt or another command as session `id` took it, `took` telling a reply that carried it out
/// (E408); a session that ended or did not start again refuses, one whose answer did not come is unknown.
pub(crate) fn took_by(asked: state::Asked, took: impl FnOnce(&SessionReply) -> bool) -> Handled {
    match asked {
        state::Asked::Reply(reply) if took(&reply) => Handled::Done,
        state::Asked::Reply(reply) if matches!(*reply, SessionReply::Sent(Err(ide_session::SendError::Ended))) => {
            refused(t("Die Sitzung ist beendet."))
        }
        state::Asked::Reply(_) => refused(t("Der Agent hat den Befehl nicht angenommen.")),
        state::Asked::NotRun(why) if why.is(refusal::NOT_WOKEN) => {
            refused(t("Der Agent ist auf dem Server nicht gestartet."))
        }
        state::Asked::NotRun(why) if why.passing => Handled::NotRun(why.reason),
        state::Asked::NotRun(_) => refused(t("Der Agent hat den Befehl nicht angenommen.")),
        state::Asked::Gone => gone(),
        state::Asked::Unknown => unknown(),
    }
}

/// Carries out `action` on `hub`, whose ids `identity` gives, or names the client that does; `images` are the files of
/// a prompt's images, which came beside the command.
#[cfg(test)]
pub(crate) fn carry_out(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    action: &Action,
    images: Vec<Attachment>,
) -> Handled {
    let by = By {
        key: None,
        actor: Actor::of(ide_core::actor::PHONE),
        sent: None,
    };
    carry_out_keyed(hub, identity, agents, action, images, &by)
}

/// [`carry_out`] for the iPhone's command `by` names, whose id a new thread or terminal is opened under, so a repeat
/// of it opens no second tab (C8).
pub(crate) fn carry_out_keyed(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    action: &Action,
    images: Vec<Attachment>,
    by: &By<'_>,
) -> Handled {
    if matches!(action, Action::UseAccount { .. } | Action::ReadUsage { .. }) {
        return accounts(hub, action);
    }
    let ids = identity.ids();
    let resolved = resolved(hub, &ids, agents, action);
    let action = resolved.as_ref().unwrap_or(action);
    if let Some(handled) = super::list::carry_out(hub, &ids, agents, action, &by.actor) {
        return handled;
    }
    if let Some(handled) = on_server(hub, identity, agents, action, (images, by)) {
        return handled;
    }
    match client_target(hub, agents, &ids, action.target()) {
        Some((connection, client)) => {
            let mut action = action.clone();
            if let Some(target) = action.target_mut() {
                *target = client;
            }
            Handled::Forward { connection, action }
        }
        None if identity.device == ide_companion::Device::Linux => refused(t("Das kann der Linux-Server nicht.")),
        None if ids.terminal_of(action.target()).is_some()
            || ids.agent_of(action.target()).is_some()
            || ids.tab_of(action.target()).is_some() =>
        {
            gone()
        }
        None => refused(t("Dafür muss Dango auf dem Mac geöffnet sein.")),
    }
}

/// `action` addressed to what runs now where its target is an id the server named a thread by earlier (E404).
fn resolved(hub: &Hub, ids: &Ids, agents: &[Agent], action: &Action) -> Option<Action> {
    let now = super::names::resolve(hub, ids, agents, action.target());
    if now == action.target() {
        return None;
    }
    let mut action = action.clone();
    *action.target_mut()? = now;
    Some(action)
}

/// Hands a command about the agent accounts to the Mac client that offers them, readdressed to its target (E238).
fn accounts(hub: &Hub, action: &Action) -> Handled {
    let Some((connection, accounts)) = hub.tabs().kept().accounts else {
        return refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    };
    let mut action = action.clone();
    if let Some(target) = action.target_mut() {
        *target = accounts.target;
    }
    Handled::Forward { connection, action }
}

/// What the server carries out itself: its terminals and sessions, and new ones where no client has the workspace.
fn on_server(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    action: &Action,
    (images, by): (Vec<Attachment>, &By<'_>),
) -> Option<Handled> {
    let ids = identity.ids();
    if ids.tab_of(action.target()).is_some() {
        return on_kept_tab(hub, &ids, action, (images, by));
    }
    if let Some(handled) = super::orders::carry_out(hub, &ids, action) {
        return Some(handled);
    }
    if let Some(handled) = alone(hub, &ids, agents, action, &by.actor) {
        return Some(handled);
    }
    let session = ids.terminal_of(action.target()).is_some() || ids.agent_of(action.target()).is_some();
    if !session
        && client_target(hub, agents, &ids, action.target()).is_none()
        && let Some(handled) = (super::git::carry_out(hub, identity, agents, action))
            .or_else(|| super::files::carry_out(hub, identity, agents, action))
            .or_else(|| super::ci::carry_out(hub, identity, agents, action, by))
    {
        return Some(handled);
    }
    let target = action.target();
    let terminal = ids.terminal_of(target).is_some();
    let agent = ids.agent_of(target).is_some();
    Some(match action {
        Action::TypeLine { session, text, running } if terminal => {
            type_line(hub, &ids, session, text, running.as_deref())
        }
        Action::Interrupt { session } if terminal => match ids.terminal_of(session) {
            Some(id) if hub.terminals().type_bytes(id, b"\x03") => Handled::Done,
            _ => gone(),
        },
        Action::Fetch(Want::Terminal { session }) if terminal => match tail(hub, &ids, session) {
            Some(tail) => Handled::Detail(Detail::Text(tail)),
            None => gone(),
        },
        Action::Close { session } if terminal || agent => close(hub, &ids, agents, (session, &by.actor)),
        Action::Prompt { session, text, .. } if agent => {
            let Some(id) = ids.agent_of(session) else {
                return Some(gone());
            };
            let mut prompt = Prompt::new(text.clone());
            prompt.message.attachments = images;
            took_by(state::ask_send(hub, id, prompt, by), |reply| {
                matches!(reply, SessionReply::Sent(Ok(_)))
            })
        }
        Action::Stop { session } if agent => stop(hub, &ids, session, (Command::StopTurn, by)),
        Action::StopTask { session, task } if agent => stop(hub, &ids, session, (Command::StopTask(task.clone()), by)),
        Action::Answer {
            session,
            entry,
            choice,
            text,
            answers,
            token,
        } if agent => {
            let given = Given {
                choice,
                text: text.as_deref(),
                answers,
            };
            answer(hub, &ids, session, (*entry, token), (&given, &by.actor))
        }
        Action::NewThread {
            workspace,
            agent,
            prompt,
            ..
        } => {
            let new = super::open::NewThread {
                workspace,
                agent,
                prompt: prompt.as_deref(),
                attachments: images,
                by,
            };
            super::open::agent_with(hub, identity, agents, new)
        }
        Action::NewTerminal {
            workspace,
            command: typed,
        } => super::open::terminal(hub, identity, agents, workspace, (typed.as_deref(), by)),
        Action::Watch { .. } => Handled::Silent,
        _ => return None,
    })
}

/// What the server does with one of its agent sessions only while no client shows it, as that client's tab holds the
/// picker and the checkpoints with the editors' buffers.
fn alone(hub: &Hub, ids: &Ids, agents: &[Agent], action: &Action, by: &Actor) -> Option<Handled> {
    let id = ids.agent_of(action.target())?;
    if client_target(hub, agents, ids, action.target()).is_some() {
        return None;
    }
    Some(match action {
        Action::Configure { model, effort, .. } => {
            super::settings::configure(hub, id, (model.as_deref(), effort.as_deref()), by)
        }
        Action::SetMode { mode, .. } => super::modes::set(hub, id, mode, by),
        Action::Fetch(Want::Changes { .. }) => super::changes::changes(hub, id),
        Action::Fetch(Want::CheckpointDiff { checkpoint, file, .. }) => super::changes::diff(hub, id, checkpoint, file),
        Action::Restore { checkpoint, head, .. } => super::changes::restore(hub, id, checkpoint, head),
        _ => return None,
    })
}

/// What the iPhone does with a tab of the server's own while nothing of it runs (E442): a prompt starts it again, as
/// after a restart, and closing closes it everywhere.
fn on_kept_tab(hub: &Hub, ids: &Ids, action: &Action, (images, by): (Vec<Attachment>, &By<'_>)) -> Option<Handled> {
    let tab = ids.tab_of(action.target())?;
    Some(match action {
        Action::Close { .. } => match crate::tabs::serve::close(hub, tab, &by.actor) {
            ide_wire::Reply::Refused(why) => Handled::Refused(why.reason),
            _ => Handled::Done,
        },
        Action::Prompt { text, .. } => {
            let session = match crate::tabs::serve::start(hub, tab, None, &by.actor) {
                Ok(opened) => opened.session,
                Err(crate::tabs::serve::NotOpened::Unclear(_)) => return Some(unknown()),
                Err(why) => return Some(Handled::Refused(why.reason().to_owned())),
            };
            let Some(session) = session else {
                return Some(refused(t("Der Agent hat den Befehl nicht angenommen.")));
            };
            let mut prompt = Prompt::new(text.clone());
            prompt.message.attachments = images;
            took_by(state::ask_send(hub, session, prompt, by), |reply| {
                matches!(reply, SessionReply::Sent(Ok(_)))
            })
        }
        Action::Watch { .. } => Handled::Silent,
        _ => refused(t("Der Agent ist auf dem Server nicht gestartet.")),
    })
}

fn type_line(hub: &Hub, ids: &Ids, session: &str, text: &str, running: Option<&str>) -> Handled {
    let Some(id) = ids.terminal_of(session) else {
        return gone();
    };
    let Some((_, _, now)) = hub.terminals().tail(id, 1, 1024) else {
        return gone();
    };
    if now.as_deref() != running {
        return refused(t("Im Terminal läuft inzwischen etwas anderes."));
    }
    let mut line = text.as_bytes().to_vec();
    line.push(b'\r');
    if hub.terminals().type_bytes(id, &line) {
        Handled::Done
    } else {
        gone()
    }
}

/// The last lines of terminal `session`, secrets masked, with the program that runs in front.
pub(crate) fn tail(hub: &Hub, ids: &Ids, session: &str) -> Option<TextTail> {
    let id = ids.terminal_of(session)?;
    let (title, mut lines, running) = hub.terminals().tail(id, TERMINAL_LINES, TAIL_BYTES)?;
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    ide_core::redact::redact_lines(&mut lines);
    let mut tail = TextTail::of(&title, lines, TERMINAL_LINES);
    tail.running = running;
    Some(tail)
}

fn close(hub: &Hub, ids: &Ids, agents: &[Agent], (session, by): (&str, &Actor)) -> Handled {
    if let Some(id) = ids.terminal_of(session) {
        hub.terminals().close(id);
        hub.tabs()
            .close(|tab| tab.backing == ide_companion::Backing::Terminal(id), by);
        return Handled::Done;
    }
    if let Some(id) = ids.agent_of(session) {
        let conversation =
            (agents.iter().find(|agent| agent.id == id)).and_then(|agent| agent.thread.session().map(str::to_owned));
        let (sender, receiver) = std::sync::mpsc::channel();
        hub.agents().end_by(
            crate::agents::Caller::server(by),
            id,
            Box::new(move |reply| {
                let _ = sender.send(reply);
            }),
        );
        let _ = receiver.recv_timeout(std::time::Duration::from_secs(5));
        hub.tabs().close(
            |tab| {
                tab.session == Some(id)
                    || conversation
                        .as_ref()
                        .is_some_and(|c| tab.backing == ide_companion::Backing::Agent(c.clone()))
            },
            by,
        );
    }
    // One already gone counts as closed.
    Handled::Done
}

/// Has agent session `session` carry out the stop `command`, unless what it aims at is over.
fn stop(hub: &Hub, ids: &Ids, session: &str, (command, by): (Command, &By<'_>)) -> Handled {
    let Some(id) = ids.agent_of(session) else {
        return gone();
    };
    // A session that does not tell its thread now is asked all the same, so a stop is never lost.
    if state::agent(hub, id).is_some_and(|agent| is_over(&agent.thread, &command, by.sent)) {
        return Handled::Done;
    }
    took_by(state::ask_command(hub, id, &command, &by.actor), |_| true)
}

/// Whether the turn or task that `command`, sent at `sent`, is to stop has ended by what `thread` says. What began
/// after the command is not what the user saw; within the clocks' allowance it still stops.
fn is_over(thread: &Thread, command: &Command, sent: Option<f64>) -> bool {
    let began_later = |began: Option<SystemTime>| {
        let began = began.and_then(|began| began.duration_since(SystemTime::UNIX_EPOCH).ok());
        (began.zip(sent)).is_some_and(|(began, sent)| began.as_secs_f64() * 1000.0 > sent + CLOCKS_MS)
    };
    let Command::StopTask(task) = command else {
        // A prompt that waits for its checkpoint shows in no thread, so an idle session is asked as well.
        return began_later(thread.working_since());
    };
    let listed = (thread.background().iter())
        .filter(|item| item.id == *task)
        .map(|item| (item.status, item.started));
    let subagents = (thread.subagents().iter())
        .filter(|subagent| subagent.task_id.as_ref() == Some(task))
        .map(|subagent| (subagent.status, Some(subagent.started)));
    !(listed.chain(subagents)).any(|(status, started)| !status.is_final() && !began_later(started))
}

/// Gives the answer `given` of `actor` to request `entry` of agent session `session`, only while it waits under `token`
/// (E283).
fn answer(
    hub: &Hub,
    ids: &Ids,
    session: &str,
    (entry, token): (u64, &str),
    (given, actor): (&Given<'_>, &Actor),
) -> Handled {
    let Some(id) = ids.agent_of(session) else {
        return gone();
    };
    let Some(SessionReply::Thread(thread)) = state::command(hub, id, &Command::Thread) else {
        return gone();
    };
    let thread_id = thread.id().to_string();
    let waiting = (thread.pending_requests().into_iter())
        .find(|found| found.id.get() == entry && view::token(&thread_id, found).as_deref() == Some(token));
    let Some(waiting) = waiting.filter(|_| !token.is_empty()) else {
        return refused(t("Die Anfrage wartet nicht mehr."));
    };
    let Some(command) = view::answer(waiting, thread.agent(), given) else {
        return refused(t("Die Antwort passt nicht zur Anfrage."));
    };
    let not_taken = || refused(t("Der Agent hat die Antwort nicht angenommen."));
    match state::ask_command(hub, id, &command, actor) {
        state::Asked::Reply(reply) => match *reply {
            SessionReply::Answered(Ok(())) => Handled::Done,
            SessionReply::Answered(Err(error)) => {
                ide_core::diag::report("answering a request from the iPhone", &error);
                not_taken()
            }
            _ => not_taken(),
        },
        state::Asked::NotRun(_) => not_taken(),
        state::Asked::Gone => gone(),
        state::Asked::Unknown => unknown(),
    }
}

#[cfg(test)]
mod tests;
