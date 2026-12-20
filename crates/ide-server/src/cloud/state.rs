//! What the server holds, read through the hub: its agent sessions with their threads, the ids the iPhone knows its
//! workspaces and sessions by, and the name and prefix of this machine.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use ide_core::actor::{self, Actor};
use ide_session::{Command, HandleCall, HandleReply, Reply as SessionReply};
use ide_thread::Thread;
use ide_wire::{Content, Refusal, Reply, refusal};

use super::carry::By;
use crate::agents::Caller;
use crate::hub::Hub;

/// How long a question to the agents' thread may take.
const ASK: Duration = Duration::from_secs(5);
/// The client number the bridge asks the agents' thread with; real clients count up from 1.
pub(crate) const CLIENT: u64 = u64::MAX;

/// An agent session of the server with its thread.
pub(crate) struct Agent {
    pub(crate) id: u64,
    pub(crate) thread: Thread,
    /// How often it finished, counted when its turn, subagents and background work stayed quiet, not when it went idle
    /// (E285).
    pub(crate) finished: u64,
}

/// The ids the iPhone knows the server's things by, all starting with the server's prefix (`mac_prefix`).
#[derive(Debug, Clone)]
pub(crate) struct Ids {
    pub(crate) prefix: String,
}

mod stable;

impl Ids {
    pub(crate) fn workspace(&self, folder: &Path) -> String {
        format!("{}-w{:016x}", self.prefix, stable::of_path(folder))
    }

    pub(crate) fn terminal(&self, id: u64) -> String {
        format!("{}-t{id}", self.prefix)
    }

    pub(crate) fn agent(&self, id: u64) -> String {
        format!("{}-a{id}", self.prefix)
    }

    /// The session id of a tab the server keeps while nothing of it runs, by the server's id of the tab.
    pub(crate) fn tab(&self, id: &str) -> String {
        format!("{}-x{id}", self.prefix)
    }

    /// The server's tab `session` names, if it is one of this server's.
    pub(crate) fn tab_of<'a>(&self, session: &'a str) -> Option<&'a str> {
        session
            .strip_prefix(&self.prefix)?
            .strip_prefix("-x")
            .filter(|id| !id.is_empty())
    }

    /// The session id of a tab only the client that shows it has, by the client's id of it.
    pub(crate) fn client(&self, client: &str) -> String {
        format!("{}-c{:016x}", self.prefix, stable::of_str(client))
    }

    /// Whether `session` names the tab the client knows as `client`.
    pub(crate) fn is_client(&self, session: &str, client: &str) -> bool {
        session == self.client(client)
    }

    /// The terminal session `session` names, if it is one of this server's.
    pub(crate) fn terminal_of(&self, session: &str) -> Option<u64> {
        session.strip_prefix(&self.prefix)?.strip_prefix("-t")?.parse().ok()
    }

    /// The agent session `session` names, if it is one of this server's.
    pub(crate) fn agent_of(&self, session: &str) -> Option<u64> {
        session.strip_prefix(&self.prefix)?.strip_prefix("-a")?.parse().ok()
    }
}

fn ask(post: impl FnOnce(crate::agents::Answer)) -> Option<Reply> {
    let (sender, receiver) = mpsc::channel();
    post(Box::new(move |reply| {
        let _ = sender.send(reply);
    }));
    receiver.recv_timeout(ASK).ok()
}

/// How a command to an agent session ended.
#[derive(Debug)]
pub(crate) enum Asked {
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
    pub(crate) fn reply(self) -> Option<SessionReply> {
        match self {
            Asked::Reply(reply) => Some(*reply),
            Asked::Gone | Asked::NotRun(_) | Asked::Unknown => None,
        }
    }
}

/// Runs `command` on agent session `id`; `None` when the session is gone or did not answer in time.
pub(crate) fn command(hub: &Hub, id: u64, command: &Command) -> Option<SessionReply> {
    ask_command(hub, id, command, &Actor::of(actor::SERVER)).reply()
}

/// Runs `command` of `actor` on agent session `id`, telling a session that is gone from an answer that did not come.
pub(crate) fn ask_command(hub: &Hub, id: u64, command: &Command, actor: &Actor) -> Asked {
    let Ok(command) = Content::of(command) else {
        return Asked::NotRun(Refusal::from(""));
    };
    asked(ask(|answer| {
        hub.agents().command(Caller::server(actor), id, &command, answer);
    }))
}

/// What the agents' thread's answer `reply` says of a command.
fn asked(reply: Option<Reply>) -> Asked {
    match reply {
        None => Asked::Unknown,
        Some(Reply::Answer(Some(answer))) => {
            (answer.read()).map_or(Asked::Unknown, |reply| Asked::Reply(Box::new(reply)))
        }
        Some(Reply::Refused(why)) if why.is(refusal::GONE) => Asked::Gone,
        Some(Reply::Refused(why)) if why.is(refusal::UNCLEAR) => Asked::Unknown,
        Some(Reply::Refused(why)) => Asked::NotRun(why),
        Some(_) => Asked::Unknown,
    }
}

/// Sends `prompt` to agent session `id`, into the turn that runs where its agent takes it there, under the iPhone's
/// command `by` names, so the server keeps it until its agent takes it (C1); without its id as [`ask_command`] does.
pub(crate) fn ask_send(hub: &Hub, id: u64, prompt: ide_session::Prompt, by: &By<'_>) -> Asked {
    let Some(key) = by.key else {
        return ask_command(hub, id, &Command::Join(prompt), &by.actor);
    };
    asked(ask(|answer| {
        hub.agents().send_keyed(id, prompt, (key, &by.actor), answer);
    }))
}

/// Sends `prompt`, the first of agent session `id`, under the iPhone's command `key` after `note` noted it, waiting for
/// its own turn; it outlives a restart from then on (E455).
pub(crate) fn ask_first(
    hub: &Hub,
    id: u64,
    prompt: ide_session::Prompt,
    (key, note, actor): (&str, crate::agents::Note, &Actor),
) -> Asked {
    asked(ask(|answer| {
        hub.agents().send_first(id, prompt, (key, note, actor), answer)
    }))
}

/// How a call to the handle of an agent session ended.
#[derive(Debug)]
pub(crate) enum HandleAsked {
    Reply(HandleReply),
    /// The server does not run the session, or the call did not run.
    NotRun,
    /// Its answer did not come in time, so whether it took effect is unknown.
    Unknown,
}

/// Runs `call` on the handle of agent session `id`, telling an answer that did not come from one that says no.
pub(crate) fn ask_handle(hub: &Hub, id: u64, call: &HandleCall) -> HandleAsked {
    let Ok(call) = Content::of(call) else {
        return HandleAsked::NotRun;
    };
    match ask(|answer| hub.agents().handle(id, &call, answer)) {
        None => HandleAsked::Unknown,
        Some(Reply::Answer(Some(answer))) => answer.read().map_or(HandleAsked::Unknown, HandleAsked::Reply),
        Some(Reply::Refused(why)) if why.is(refusal::UNCLEAR) => HandleAsked::Unknown,
        Some(_) => HandleAsked::NotRun,
    }
}

/// The checkpoints agent session `id` took, with its folder; `None` when the server does not run it.
pub(crate) fn checkpoints(hub: &Hub, id: u64) -> Option<crate::agents::Kept> {
    let (sender, receiver) = mpsc::channel();
    hub.agents().checkpoints(
        id,
        Box::new(move |kept| {
            let _ = sender.send(kept);
        }),
    );
    receiver.recv_timeout(ASK).ok().flatten()
}

/// Agent session `id` with its thread, while the server runs it.
pub(crate) fn agent(hub: &Hub, id: u64) -> Option<Agent> {
    threads(hub, Some(vec![id]))?.pop()
}

/// The name of the session with `thread`: its title, else its agent's name.
pub(crate) fn name_of(thread: &Thread) -> String {
    match thread.title() {
        "" => thread.agent().to_owned(),
        title => title.to_owned(),
    }
}

/// The agent sessions the server runs, with their threads, for tests whose agents' thread answers.
#[cfg(test)]
pub(crate) fn agents(hub: &Hub) -> Vec<Agent> {
    running(hub).unwrap_or_default()
}

/// The agent sessions the server runs, with their threads; `None` when the agents' thread did not answer in time,
/// which says nothing about which run (E405).
pub(crate) fn running(hub: &Hub) -> Option<Vec<Agent>> {
    threads(hub, None)
}

fn threads(hub: &Hub, ids: Option<Vec<u64>>) -> Option<Vec<Agent>> {
    let (sender, receiver) = mpsc::channel();
    hub.agents().threads(
        ids,
        Box::new(move |threads| {
            let _ = sender.send(threads);
        }),
    );
    let threads = receiver.recv_timeout(hub.agents().patience()).ok()?;
    let agents = (threads.into_iter()).map(|(id, thread)| Agent {
        id,
        thread,
        finished: hub.agents().finished(id),
    });
    Some(agents.collect())
}

pub(crate) fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `folder` with `~` for the home folder.
pub(crate) fn shown(folder: &Path) -> String {
    let home = ide_core::paths::home();
    match folder.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    }
}

/// This machine's name, as the iPhone lists it.
pub(crate) fn host_name() -> String {
    ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .iter()
        .find_map(|file| {
            let name = std::fs::read_to_string(file).ok()?;
            let name = name.trim();
            (!name.is_empty()).then(|| name.to_owned())
        })
        .unwrap_or_else(|| "Linux".to_owned())
}

/// What the server's ids start with: the machine's id and the bundle id in hex, without a `-`, which ends a prefix.
pub(crate) fn prefix() -> String {
    let machine = std::fs::read_to_string("/etc/machine-id")
        .ok()
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(|| format!("{:016x}", stable::of_str(&host_name())));
    let bundle: String = (ide_core::identity::identity().bundle_id.bytes())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{machine}.{bundle}.0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_ids_carry_the_prefix_and_read_back() {
        let ids = Ids {
            prefix: "abc.def.0".into(),
        };
        assert_eq!(ids.terminal_of(&ids.terminal(42)), Some(42));
        assert_eq!(ids.agent_of(&ids.agent(7)), Some(7));
        assert_eq!(ids.agent_of(&ids.terminal(7)), None);
        assert_eq!(ids.terminal_of("other.0-t1"), None);
        let workspace = ids.workspace(Path::new("/home/dev/app"));
        assert_eq!(ide_companion::mac_prefix(&workspace), "abc.def.0");
        assert_eq!(ide_companion::mac_prefix(&ids.agent(1)), "abc.def.0");
    }

    #[test]
    fn client_tabs_have_ids_of_their_own() {
        let ids = Ids {
            prefix: "abc.def.0".into(),
        };
        let tab = ids.client("local-7.1-2");
        assert!(tab.starts_with("abc.def.0-c"));
        assert!(ids.is_client(&tab, "local-7.1-2"));
        assert!(!ids.is_client(&tab, "local-7.1-3"));
        assert_eq!(ids.terminal(3), "abc.def.0-t3");
        assert_eq!(ids.workspace(Path::new("/a")), ids.workspace(Path::new("/a")));
        assert_ne!(ids.workspace(Path::new("/a")), ids.workspace(Path::new("/b")));
        assert_eq!(ids.terminal_of("abc.def.0-tx"), None);
    }

    #[test]
    fn folders_are_named_and_shown_with_the_home_folder_short() {
        assert_eq!(folder_name(Path::new("/w/app")), "app");
        assert_eq!(folder_name(Path::new("/")), "/");
        let home = ide_core::paths::home();
        assert_eq!(shown(&home), "~");
        assert_eq!(shown(&home.join("code").join("app")), "~/code/app");
        assert_eq!(shown(Path::new("/nowhere-at-all/app")), "/nowhere-at-all/app");
    }

    #[test]
    fn this_machine_has_a_name_and_a_prefix_without_a_dash() {
        assert!(!host_name().is_empty());
        let prefix = prefix();
        assert!(prefix.ends_with(".0"), "{prefix}");
        assert!(!prefix.contains('-'), "{prefix}");
        assert_eq!(prefix.split('.').count(), 3, "{prefix}");
        assert_eq!(prefix, super::prefix(), "the same machine, the same prefix");
    }

    #[test]
    fn a_session_the_server_does_not_run_answers_nothing() {
        let hub = Hub::new("9.9.9", |_| {});
        assert!(command(&hub, 41, &Command::Thread).is_none());
        assert!(matches!(
            ask_handle(&hub, 41, &HandleCall::SessionId),
            HandleAsked::Reply(_) | HandleAsked::NotRun
        ));
        assert!(checkpoints(&hub, 41).is_none());
        assert!(agent(&hub, 41).is_none());
        assert!(agents(&hub).is_empty());
    }
}
