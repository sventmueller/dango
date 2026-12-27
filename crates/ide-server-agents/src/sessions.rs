//! What the server's own parts ask of its agent sessions, waiting for the answer: which run with their threads, and the
//! commands the server gives them itself.

use std::sync::mpsc;
use std::time::Duration;

use ide_session::{Command, HandleCall, HandleReply, Prompt, Reply as SessionReply};
use ide_thread::Thread;
use ide_thread::actor::{self, Actor};
use ide_wire::{Refusal, refusal};

use crate::agents::{Agents, Answer, Caller, Kept, Note};

/// How long a question to the agents' thread may take.
const ASK: Duration = Duration::from_secs(5);

/// An agent session of the server with its thread.
pub struct Agent {
    pub id: u64,
    pub thread: Thread,
    /// How often it finished, counted when its turn, subagents and background work stayed quiet, not when it went idle.
    pub finished: u64,
}

/// What `post` is answered; `None` when no answer came in time.
fn ask<T: Send + 'static>(post: impl FnOnce(Answer<T>)) -> Option<Result<T, Refusal>> {
    let (sender, receiver) = mpsc::channel();
    post(Box::new(move |reply| {
        let _ = sender.send(reply);
    }));
    receiver.recv_timeout(ASK).ok()
}

/// How a command to an agent session ended.
#[derive(Debug)]
pub enum Asked {
    Reply(Box<SessionReply>),
    /// The server does not run the session.
    Gone,
    /// The command did not run, for the reason the agents' thread gave.
    NotRun(Refusal),
    /// Whether the command took effect is unknown: its answer did not come in time, or the agents' thread stopped
    /// while it ran.
    Unknown,
}

impl Asked {
    pub fn reply(self) -> Option<SessionReply> {
        match self {
            Asked::Reply(reply) => Some(*reply),
            Asked::Gone | Asked::NotRun(_) | Asked::Unknown => None,
        }
    }
}

/// Runs `command` on agent session `id`; `None` when the session is gone or did not answer in time.
pub fn command(agents: &Agents, id: u64, command: Command) -> Option<SessionReply> {
    ask_command(agents, id, command, &Actor::of(actor::SERVER)).reply()
}

/// Runs `command` of `actor` on agent session `id`, telling a session that is gone from an answer that did not come.
pub fn ask_command(agents: &Agents, id: u64, command: Command, actor: &Actor) -> Asked {
    asked(ask(|answer| {
        agents.command(Caller::server(actor), id, command, answer);
    }))
}

/// What the agents' thread's answer `reply` says of a command.
fn asked(reply: Option<Result<SessionReply, Refusal>>) -> Asked {
    match reply {
        None => Asked::Unknown,
        Some(Ok(reply)) => Asked::Reply(Box::new(reply)),
        Some(Err(why)) if why.is(refusal::GONE) => Asked::Gone,
        Some(Err(why)) if why.is(refusal::UNCLEAR) => Asked::Unknown,
        Some(Err(why)) => Asked::NotRun(why),
    }
}

/// Sends `prompt` to agent session `id`, into the turn that runs where its agent takes it there, under `key`, so the
/// server keeps it until its agent takes it; without a key as [`ask_command`] does.
pub fn ask_send(agents: &Agents, id: u64, prompt: Prompt, (key, actor): (Option<&str>, &Actor)) -> Asked {
    let Some(key) = key else {
        return ask_command(agents, id, Command::Join(prompt), actor);
    };
    asked(ask(|answer| {
        agents.send_keyed(id, prompt, (key, actor), answer);
    }))
}

/// Sends `prompt`, the first of agent session `id`, under `key` after `note` noted it, waiting for its own turn; it
/// outlives a restart from then on.
pub fn ask_first(agents: &Agents, id: u64, prompt: Prompt, keyed: (&str, Note, &Actor)) -> Asked {
    asked(ask(|answer| agents.send_first(id, prompt, keyed, answer)))
}

/// How a call to the handle of an agent session ended.
#[derive(Debug)]
pub enum HandleAsked {
    Reply(HandleReply),
    /// The server does not run the session, or the call did not run.
    NotRun,
    /// Its answer did not come in time, so whether it took effect is unknown.
    Unknown,
}

/// Runs `call` on the handle of agent session `id`, telling an answer that did not come from one that says no.
pub fn ask_handle(agents: &Agents, id: u64, call: HandleCall) -> HandleAsked {
    match ask(|answer| agents.handle(id, call, answer)) {
        None => HandleAsked::Unknown,
        Some(Ok(reply)) => HandleAsked::Reply(reply),
        Some(Err(why)) if why.is(refusal::UNCLEAR) => HandleAsked::Unknown,
        Some(Err(_)) => HandleAsked::NotRun,
    }
}

/// The checkpoints agent session `id` took, with its folder; `None` when the server does not run it.
pub fn checkpoints(agents: &Agents, id: u64) -> Option<Kept> {
    let (sender, receiver) = mpsc::channel();
    agents.checkpoints(
        id,
        Box::new(move |kept| {
            let _ = sender.send(kept);
        }),
    );
    receiver.recv_timeout(ASK).ok().flatten()
}

/// Whether agent session `id` works, a prompt that waits included; `None` when no answer came in time.
pub fn works(agents: &Agents, id: u64) -> Option<bool> {
    let (sender, receiver) = mpsc::channel();
    agents.works(
        id,
        Box::new(move |works| {
            let _ = sender.send(works);
        }),
    );
    receiver.recv_timeout(ASK).ok()
}

/// Whether agent session `id` runs in its agent's sandbox; `None` when no answer came in time.
pub fn sandboxed(agents: &Agents, id: u64) -> Option<bool> {
    let (sender, receiver) = mpsc::channel();
    agents.sandboxed(
        id,
        Box::new(move |sandboxed| {
            let _ = sender.send(sandboxed);
        }),
    );
    receiver.recv_timeout(ASK).ok()
}

/// Agent session `id` with its thread, while the server runs it.
pub fn agent(agents: &Agents, id: u64) -> Option<Agent> {
    threads(agents, Some(vec![id]))?.pop()
}

/// The agent sessions the server runs, with their threads, for tests whose agents' thread answers.
#[cfg(any(test, feature = "testing"))]
pub fn agents(agents: &Agents) -> Vec<Agent> {
    running(agents).unwrap_or_default()
}

/// The agent sessions the server runs, with their threads; `None` when the agents' thread did not answer in time,
/// which says nothing about which run.
pub fn running(agents: &Agents) -> Option<Vec<Agent>> {
    threads(agents, None)
}

fn threads(agents: &Agents, ids: Option<Vec<u64>>) -> Option<Vec<Agent>> {
    let (sender, receiver) = mpsc::channel();
    agents.threads(
        ids,
        Box::new(move |threads| {
            let _ = sender.send(threads);
        }),
    );
    let threads = receiver.recv_timeout(agents.patience()).ok()?;
    let found = (threads.into_iter()).map(|(id, thread)| Agent {
        id,
        thread,
        finished: agents.finished(id),
    });
    Some(found.collect())
}

/// Ends agent session `id` for `by`, waiting a while for it.
pub fn end(agents: &Agents, id: u64, by: &Actor) {
    let _ = ask(|answer| agents.end_by(Caller::server(by), id, answer));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_the_server_does_not_run_answers_nothing() {
        let hub = crate::testing::Server::new();
        assert!(command(hub.agents(), 41, Command::Thread).is_none());
        assert!(matches!(
            ask_handle(hub.agents(), 41, HandleCall::SessionId),
            HandleAsked::Reply(_) | HandleAsked::NotRun
        ));
        assert!(checkpoints(hub.agents(), 41).is_none());
        assert!(agent(hub.agents(), 41).is_none());
        assert!(agents(hub.agents()).is_empty());
    }
}
