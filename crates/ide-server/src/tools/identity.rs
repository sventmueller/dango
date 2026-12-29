//! Whether the program at the other end of a connection belongs to the agent it speaks for. Its process proves it: it
//! runs below the agent of the thread, or it is an app with windows, where the own agent runs (docs/phase-40.md, R218).

use std::os::unix::net::UnixStream;
use std::sync::Arc;

use ide_core::{LockRepairing, system};
use ide_mcp::link::{Hello, Reason};
use ide_process::Supervisor;
use ide_wire::capability::CENTRAL;

use crate::clients::Client;
use crate::hub::Hub;
use crate::origin::Origin;
use crate::tool_book::App;

const FOREIGN: &str = "This program does not run below the agent of the thread it names, so it cannot act for it. Only the agent the thread was started with can use these tools.";

const UNPROVEN: &str = "This program was not started for the thread it names. If it was, ask the user to close the thread and open it again.";

const OWN: &str = "This program runs below an agent that was started here, so it cannot act as one from outside. Only the tools that agent was given count.";

/// How far up the processes above one are followed.
const DEEPEST: usize = 64;

/// Notes the process of client `id`, whose connection is `stream`; one with windows may be the user's app.
pub(crate) fn app_came(hub: &Hub, id: u64, stream: &UnixStream, has_windows: bool) {
    let pid = ide_wire::peer_pid(stream)
        .inspect_err(|error| ide_core::diag::report("telling which app came", error))
        .unwrap_or_default();
    let app = App {
        id,
        pid,
        proven: has_windows && pid != 0 && crate::connectors::is_the_app(stream),
    };
    let mut apps = hub.tool_server().apps.0.lock_repairing("the apps that came", |_| {});
    apps.retain(|app| hub.connected().get(app.id).is_some());
    apps.push(app);
}

/// Whether client `client` is the user's own app on this machine, which alone reaches the central workspace: no device, no
/// other server, no agent and no command line. One that moved to a server without a Mac's app is reached by the app on
/// the user's Mac, over ssh or as a paired Mac.
pub(crate) fn reaches_central(hub: &Hub, client: u64) -> bool {
    let on_a_mac = hub.central().is_born();
    let may = |client: &Arc<dyn Client>| match client.origin() {
        // An iPhone only ever comes over the network.
        Origin::Local => (client.info()).is_some_and(|info| info.kind != ide_wire::ClientKind::Phone),
        origin => !on_a_mac && origin.is_the_users(),
    };
    let can = |client: Arc<dyn Client>| client.can(CENTRAL) && may(&client);
    hub.connected().get(client).is_some_and(can) && hub.central().is_kept() && crate::linked::may_manage(hub, client)
}

fn is_app(hub: &Hub, pid: u32) -> bool {
    let apps = hub
        .tool_server()
        .apps
        .0
        .lock_repairing("the apps that came", |_| {})
        .clone();
    (apps.into_iter())
        .any(|app| app.pid == pid && hub.connected().get(app.id).is_some_and(|client| client.has_windows()))
}

/// Refuses a program that names a thread whose agent it does not belong to, or that names none though it runs below an
/// agent started here, which would shed the limits of that one; else what tells the agent outside that
/// started it from others, empty for one of a thread.
pub(super) fn prove(hub: &Hub, hello: &Hello, stream: &UnixStream) -> Result<String, Reason> {
    let pid = ide_wire::peer_pid(stream).map_err(|error| format!("The server cannot tell who calls: {error}"))?;
    match &hello.thread {
        Some(thread) if speaks_for(hub, thread, pid) => {
            // Below Codex's shared server the processes of its threads look the same.
            let shares = !is_app(hub, pid) && shares_codex(thread);
            let proven = !shares || hub.tool_server().proofs.holds(thread, hello.proof.as_deref());
            (proven.then(String::new)).ok_or_else(|| UNPROVEN.into())
        }
        Some(_) => Err(FOREIGN.into()),
        None if belongs_here(hub, pid) => Err(OWN.into()),
        None => Ok(starter(pid)),
    }
}

/// The process that started `pid`, with when it did, as the system hands numbers out again.
fn starter(pid: u32) -> String {
    let of = |pid: u32| Some((pid, system::status(pid)?));
    let own = of(pid);
    let above = own.and_then(|(_, status)| of(status.parent).filter(|(parent, _)| *parent > 1));
    (above.or(own)).map_or_else(|| pid.to_string(), |(pid, status)| format!("{pid}.{}", status.started))
}

fn speaks_for(hub: &Hub, thread: &str, pid: u32) -> bool {
    let agents = Supervisor::global();
    let is_own = |held: &ide_process::Held| held.owner.as_deref() == Some(thread);
    match agents.agent_above(pid) {
        Some(held) if is_own(&held) => return true,
        // Codex's shared server may have been started by one of the sessions that join it.
        Some(held) if !joins_shared_codex(held.root) => return false,
        _ => {}
    }
    let above = above(pid);
    match agents.agents().iter().find(|held| is_own(held)) {
        Some(own) => {
            is_app(hub, pid) || (joins_shared_codex(own.root) && above.iter().any(|pid| is_shared_codex(*pid)))
        }
        None => above.iter().any(|pid| is_app(hub, *pid)),
    }
}

fn shares_codex(thread: &str) -> bool {
    let agents = Supervisor::global().agents();
    let own = agents.iter().find(|held| held.owner.as_deref() == Some(thread));
    own.is_some_and(|held| joins_shared_codex(held.root))
}

/// Whether `pid` runs below an agent of the server or, as what the own agent starts, below an app.
fn belongs_here(hub: &Hub, pid: u32) -> bool {
    let above = above(pid);
    match Supervisor::global().agent_above(pid) {
        // Codex's shared server also serves sessions the user started elsewhere.
        Some(held) => !(joins_shared_codex(held.root) && above.iter().any(|pid| is_shared_codex(*pid))),
        None => above.iter().any(|pid| is_app(hub, *pid)),
    }
}

/// `pid` and the processes above it.
fn above(pid: u32) -> Vec<u32> {
    std::iter::successors(Some(pid), |pid| system::status(*pid).map(|status| status.parent))
        .take_while(|pid| *pid > 1)
        .take(DEEPEST)
        .collect()
}

fn arguments(pid: u32) -> Vec<String> {
    let pid = i32::try_from(pid).ok();
    (pid.and_then(|pid| system::arguments(pid, &mut Vec::new()))).unwrap_or_default()
}

/// Whether agent `pid` only passes on between the server and Codex's shared one, which starts the tools' program then.
fn joins_shared_codex(pid: u32) -> bool {
    joins(&arguments(pid))
}

fn joins(arguments: &[String]) -> bool {
    arguments.windows(2).any(|pair| pair == ["app-server", "proxy"])
}

fn is_shared_codex(pid: u32) -> bool {
    let arguments = arguments(pid);
    serves(&arguments) && !joins(&arguments)
}

fn serves(arguments: &[String]) -> bool {
    // Installed with npm, Codex runs behind Node.
    let is_codex = (arguments.iter().take(2))
        .filter_map(|argument| std::path::Path::new(argument).file_name()?.to_str())
        .any(|name| name == "codex" || name == "codex.js");
    is_codex && arguments.iter().any(|argument| argument == "app-server")
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use ide_process::{Kind, OWNER};

    use super::*;

    #[test]
    fn only_what_runs_below_a_threads_agent_speaks_for_it() {
        let hub = Hub::new("9.9.9", |_| {});
        let thread = "thread-of-the-identity-test";
        let mut agent = Command::new("/bin/sh");
        agent
            .args(["-c", "sleep 60 & echo $!; wait"])
            .env(OWNER, thread)
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let mut spawned = Supervisor::global().spawn(agent, Kind::Agent, "agent").expect("starts");
        let mut said = String::new();
        BufReader::new(spawned.stdout.take().expect("piped"))
            .read_line(&mut said)
            .expect("read");
        let below = said.trim().parse().expect("a number");
        assert!(speaks_for(&hub, thread, below));
        assert!(!speaks_for(&hub, "another thread", below), "not for another thread");
        assert!(!speaks_for(&hub, thread, std::process::id()), "not from beside it");
        assert!(belongs_here(&hub, below) && !belongs_here(&hub, std::process::id()));
        Supervisor::global().stop(spawned.id, std::time::Duration::from_millis(200));
    }

    #[test]
    fn an_agent_outside_is_told_by_the_process_that_started_the_program() {
        let (stream, _other) = UnixStream::pair().expect("a pair");
        let hub = Hub::new("9.9.9", |_| {});
        let above = system::status(std::process::id()).expect("runs").parent;
        let told = prove(&hub, &Hello::default(), &stream).expect("no thread to prove");
        assert!(told.starts_with(&format!("{above}.")), "{told}");
    }

    #[test]
    fn codexs_shared_server_is_told_from_the_sessions_that_join_it() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let daemon = words("/opt/codex/bin/codex app-server --listen unix://");
        let session = words("node /opt/bin/codex app-server proxy");
        assert!(serves(&daemon) && !joins(&daemon));
        assert!(joins(&session));
        assert!(!serves(&words("/bin/zsh -c codex-app-server")));
    }
}
