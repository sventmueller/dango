//! The iPhone's commands for this server, mapped onto the hub: lines and Ctrl-C for its terminals, prompts, stops and
//! answers for its agent sessions, the last lines of a terminal as a detail, and new threads and terminals in a
//! workspace no client has open (`open`); orders go to the server app's factory (`orders`). While no client shows an
//! agent session, the server also switches its model (`settings`) and reads and restores its checkpoints (`changes`).
//! A workspace's Git (`git`), files (`files`) and CI (`ci`) the server reads and changes itself while no client has the workspace open; what only a
//! Mac client can do goes to the client that has the workspace or tab open, without one it is refused with a reason.

use ide_companion::{Action, Detail, TAIL_BYTES, TERMINAL_LINES, TextTail, Want};
use ide_session::{Command, Prompt, Reply as SessionReply};
use ide_thread::Attachment;
use splat_i18n::t;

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
    /// Nothing to answer, as for what only says which sessions an iPhone shows.
    Silent,
    /// For the Mac client of hub connection `connection`, with the action readdressed to its ids.
    Forward { connection: u64, action: Action },
}

pub(crate) fn refused(why: &str) -> Handled {
    Handled::Refused(why.to_owned())
}

fn gone() -> Handled {
    refused(t("Die Sitzung gibt es auf dem Server nicht mehr."))
}

/// Carries out `action` on `hub`, whose ids `identity` gives, or names the client that does; `images` are the files of
/// a prompt's images, which came beside the command.
pub(crate) fn carry_out(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    action: &Action,
    images: Vec<Attachment>,
) -> Handled {
    if matches!(action, Action::UseAccount { .. } | Action::ReadUsage { .. }) {
        return accounts(hub, action);
    }
    let ids = identity.ids();
    if let Some(handled) = super::list::carry_out(hub, &ids, action) {
        return handled;
    }
    if let Some(handled) = on_server(hub, identity, agents, action, images) {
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
        None if ids.terminal_of(action.target()).is_some() || ids.agent_of(action.target()).is_some() => gone(),
        None => refused(t("Dafür muss Dango auf dem Mac geöffnet sein.")),
    }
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
    images: Vec<Attachment>,
) -> Option<Handled> {
    let ids = identity.ids();
    if let Some(handled) = super::orders::carry_out(hub, &ids, action) {
        return Some(handled);
    }
    if let Some(handled) = alone(hub, &ids, agents, action) {
        return Some(handled);
    }
    let session = ids.terminal_of(action.target()).is_some() || ids.agent_of(action.target()).is_some();
    if !session
        && client_target(hub, agents, &ids, action.target()).is_none()
        && let Some(handled) = (super::git::carry_out(hub, identity, agents, action))
            .or_else(|| super::files::carry_out(hub, identity, agents, action))
            .or_else(|| super::ci::carry_out(hub, identity, agents, action))
    {
        return Some(handled);
    }
    let target = action.target();
    let terminal = ids.terminal_of(target).is_some();
    let agent = ids.agent_of(target).is_some();
    let shown = || client_target(hub, agents, &ids, target).is_some();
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
        Action::Close { session } if (terminal || agent) && !shown() => close(hub, &ids, agents, session),
        Action::Prompt { session, text, .. } if agent => {
            let mut prompt = Prompt::new(text.clone());
            prompt.message.attachments = images;
            on_agent(hub, &ids, session, &Command::Send(prompt), |reply| {
                matches!(reply, SessionReply::Sent(Ok(_)))
            })
        }
        Action::Stop { session } if agent => on_agent(hub, &ids, session, &Command::StopTurn, |_| true),
        Action::StopTask { session, task } if agent => {
            on_agent(hub, &ids, session, &Command::StopTask(task.clone()), |_| true)
        }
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
            answer(hub, &ids, session, *entry, token, &given)
        }
        Action::NewThread {
            workspace,
            agent,
            prompt,
        } if !shown() => super::open::agent(hub, identity, agents, workspace, agent, prompt.as_deref()),
        Action::NewTerminal { workspace, command } if !shown() => {
            super::open::terminal(hub, identity, agents, workspace, command.as_deref())
        }
        Action::Watch { .. } => Handled::Silent,
        _ => return None,
    })
}

/// What the server does with one of its agent sessions only while no client shows it, as that client's tab holds the
/// picker and the checkpoints with the editors' buffers.
fn alone(hub: &Hub, ids: &Ids, agents: &[Agent], action: &Action) -> Option<Handled> {
    let id = ids.agent_of(action.target())?;
    if client_target(hub, agents, ids, action.target()).is_some() {
        return None;
    }
    Some(match action {
        Action::Configure { model, effort, .. } => {
            super::settings::configure(hub, id, model.as_deref(), effort.as_deref())
        }
        Action::Fetch(Want::Changes { .. }) => super::changes::changes(hub, id),
        Action::Fetch(Want::CheckpointDiff { checkpoint, file, .. }) => super::changes::diff(hub, id, checkpoint, file),
        Action::Restore { checkpoint, head, .. } => super::changes::restore(hub, id, checkpoint, head),
        _ => return None,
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

fn close(hub: &Hub, ids: &Ids, agents: &[Agent], session: &str) -> Handled {
    if let Some(id) = ids.terminal_of(session) {
        hub.terminals().close(id);
        hub.tabs()
            .close(|tab| tab.backing == ide_companion::Backing::Terminal(id));
        return Handled::Done;
    }
    if let Some(id) = ids.agent_of(session) {
        let conversation =
            (agents.iter().find(|agent| agent.id == id)).and_then(|agent| agent.thread.session().map(str::to_owned));
        let (sender, receiver) = std::sync::mpsc::channel();
        hub.agents().end(
            id,
            Box::new(move |reply| {
                let _ = sender.send(reply);
            }),
        );
        let _ = receiver.recv_timeout(std::time::Duration::from_secs(5));
        hub.tabs().close(|tab| {
            tab.session == Some(id)
                || conversation
                    .as_ref()
                    .is_some_and(|c| tab.backing == ide_companion::Backing::Agent(c.clone()))
        });
    }
    // One already gone counts as closed.
    Handled::Done
}

fn on_agent(hub: &Hub, ids: &Ids, session: &str, command: &Command, took: fn(&SessionReply) -> bool) -> Handled {
    let Some(id) = ids.agent_of(session) else {
        return gone();
    };
    match state::command(hub, id, command) {
        Some(reply) if took(&reply) => Handled::Done,
        Some(_) => refused(t("Der Agent hat den Befehl nicht angenommen.")),
        None => gone(),
    }
}

/// Gives the answer to request `entry` of agent session `session`, only while it waits under `token` (E283).
fn answer(hub: &Hub, ids: &Ids, session: &str, entry: u64, token: &str, given: &Given<'_>) -> Handled {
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
    match state::command(hub, id, &command) {
        Some(SessionReply::Answered(Ok(()))) => Handled::Done,
        Some(SessionReply::Answered(Err(error))) => {
            ide_core::diag::report("answering a request from the iPhone", &error);
            refused(t("Der Agent hat die Antwort nicht angenommen."))
        }
        Some(_) => refused(t("Der Agent hat die Antwort nicht angenommen.")),
        None => gone(),
    }
}

#[cfg(test)]
mod tests;
