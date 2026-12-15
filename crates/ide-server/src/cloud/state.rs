//! What the server holds, read through the hub: its agent sessions with their threads, the ids the iPhone knows its
//! workspaces and sessions by, and the name and prefix of this machine.

use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use ide_session::{Command, HandleCall, HandleReply, Reply as SessionReply};
use ide_thread::Thread;
use ide_wire::Reply;

use crate::hub::Hub;

/// How long a question to the agents' thread may take.
const ASK: Duration = Duration::from_secs(5);
/// The client number the bridge asks the agents' thread with; real clients count up from 1.
const CLIENT: u64 = u64::MAX;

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

fn hash(value: impl Hash) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

impl Ids {
    pub(crate) fn workspace(&self, folder: &Path) -> String {
        format!("{}-w{:016x}", self.prefix, hash(folder))
    }

    pub(crate) fn terminal(&self, id: u64) -> String {
        format!("{}-t{id}", self.prefix)
    }

    pub(crate) fn agent(&self, id: u64) -> String {
        format!("{}-a{id}", self.prefix)
    }

    /// The session id of a tab only the client that shows it has, by the client's id of it.
    pub(crate) fn client(&self, client: &str) -> String {
        format!("{}-c{:016x}", self.prefix, hash(client))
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

/// Runs `command` on agent session `id`; `None` when the session is gone or did not answer in time.
pub(crate) fn command(hub: &Hub, id: u64, command: &Command) -> Option<SessionReply> {
    let json = serde_json::to_string(command).ok()?;
    match ask(|answer| hub.agents().command(CLIENT, id, json, answer))? {
        Reply::Answer(Some(json)) => serde_json::from_str(&json).ok(),
        _ => None,
    }
}

/// Runs `call` on the handle of agent session `id`; `None` when the session is gone or did not answer in time.
pub(crate) fn handle(hub: &Hub, id: u64, call: &HandleCall) -> Option<HandleReply> {
    let json = serde_json::to_string(call).ok()?;
    match ask(|answer| hub.agents().handle(id, json, answer))? {
        Reply::Answer(Some(json)) => serde_json::from_str(&json).ok(),
        _ => None,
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
    threads(hub, Some(vec![id])).pop()
}

/// The agent sessions the server runs, with their threads.
pub(crate) fn agents(hub: &Hub) -> Vec<Agent> {
    threads(hub, None)
}

fn threads(hub: &Hub, ids: Option<Vec<u64>>) -> Vec<Agent> {
    let (sender, receiver) = mpsc::channel();
    hub.agents().threads(
        ids,
        Box::new(move |threads| {
            let _ = sender.send(threads);
        }),
    );
    let threads = receiver.recv_timeout(ASK).unwrap_or_default();
    (threads.into_iter())
        .map(|(id, thread)| Agent {
            id,
            thread,
            finished: hub.agents().finished(id),
        })
        .collect()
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
        .unwrap_or_else(|| {
            let mut hasher = std::hash::DefaultHasher::new();
            host_name().hash(&mut hasher);
            format!("{:016x}", hasher.finish())
        });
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
        assert!(handle(&hub, 41, &HandleCall::SessionId).is_none());
        assert!(checkpoints(&hub, 41).is_none());
        assert!(agent(&hub, 41).is_none());
        assert!(agents(&hub).is_empty());
    }
}
