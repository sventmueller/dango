//! Reaching an added server, off the main thread: the ssh connection to its machine, the server installed there where
//! the machine has none and the app carries one for it, and a connection to that server through `ide-server bridge`
//! over ssh, whose list changes the app then hears of.

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ide_core::explain::{Explain, Explained};
use ide_remote::{Connection, State};
use ide_server_client::{Client, ConnectError};
use ide_wire::{Behind, Call, ClientKind, Event, Reply, WorkspaceList, capability};
use splat_i18n::t;

use crate::added::{Lost, Mismatch};

/// How long a call to an added server may take.
pub const ASK: Duration = Duration::from_secs(20);
/// How long ssh may take to connect, questions answered from the keychain included.
const CONNECTING: Duration = Duration::from_secs(60);
/// How long the app waits before it tries a server again whose connection ended.
pub const AGAIN: Duration = Duration::from_secs(30);

/// The server through `connection`, opened, installed and bridged; what went wrong otherwise. One the app installed
/// before an update gives way to the app's own, where nothing runs in it. `carries` gives the server the app brings
/// for a processor, `version` is the app's.
pub fn reach(
    connection: &Arc<Connection>,
    carries: impl Fn(&str) -> Option<PathBuf>,
    version: &str,
) -> Result<Client, Lost> {
    opened(connection)?;
    let found = connection.probe(&[]).server;
    let identity = ide_core::identity();
    if found.server.is_none() || found.wants_update(&identity.version) {
        let installed = carried(found.arch, carries).and_then(|program| {
            ide_remote::server::install(connection, &program, &identity.bundle_id, &identity.version)
                .map_err(not_installed)
        });
        match installed {
            Err(why) if found.server.is_some() => ide_core::diag::report("updating an added server", why.0),
            installed => drop(installed?),
        }
    }
    let connect = || {
        Client::reach_for(
            || bridge(connection),
            ClientKind::Bridge,
            version,
            &[capability::CENTRAL],
        )
    };
    let mut reached = connect();
    if reached.as_ref().is_err_and(ConnectError::is_of_another_version)
        && matches!(
            ide_remote::server::restart_if_idle(connection),
            Ok(ide_remote::server::IdleRestart::Restarted)
        )
    {
        reached = connect();
    }
    usable(reached)
}

/// The server `reached` gave, when both sides are of versions that can list its workspaces together.
fn usable(reached: Result<Client, ConnectError>) -> Result<Client, Lost> {
    let behind = match &reached {
        Ok(client) if client.can(capability::WORKSPACES) => None,
        Ok(_) => Some((
            t("Server veraltet"),
            t("Der Server bietet keine Arbeitsbereiche an. Aktualisiere den Server.").to_owned(),
        )),
        Err(error) if error.is_of_another_version() => {
            let brief = match error.behind() {
                Some(Behind::Client) => t("App veraltet"),
                Some(Behind::Server) => t("Server veraltet"),
                None => t("Andere Version"),
            };
            Some((brief, error.explain()))
        }
        Err(_) => None,
    };
    match behind {
        Some((brief, why)) => Err(Lost::Mismatch(Mismatch { brief, why })),
        None => reached.map_err(|error| Explained::of(&error).into()),
    }
}

fn said(text: &str) -> Explained {
    Explained(text.to_owned())
}

/// The server this app carries for a machine with processor `arch`.
fn carried(arch: Option<&str>, carries: impl Fn(&str) -> Option<PathBuf>) -> Result<PathBuf, Explained> {
    let arch = arch.ok_or_else(|| said(t("Für diesen Rechner gibt es keinen Server.")))?;
    carries(arch).ok_or_else(|| said(t("Diese App bringt keinen Server für den Rechner mit.")))
}

fn not_installed(failed: ide_remote::server::Failed) -> Explained {
    match failed {
        ide_remote::server::Failed::CannotRun => said(t(
            "Der Rechner führt keine Programme aus ~/.local/state aus; der Ordner ist wohl mit „noexec“ eingebunden.",
        )),
        ide_remote::server::Failed::Other(why) => Explained(why),
    }
}

/// Opens `connection` and waits until ssh connected or gave up.
fn opened(connection: &Arc<Connection>) -> Result<(), Explained> {
    let (heard, states) = mpsc::channel();
    connection.open(move |state| {
        let _ = heard.send(state.clone());
    });
    let deadline = Instant::now() + CONNECTING;
    loop {
        match connection.state() {
            State::Connected => return Ok(()),
            State::Failed(why) | State::Disconnected(why) => return Err(Explained(why)),
            State::Closed | State::Connecting => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(said(t("Der Rechner antwortet nicht.")));
        }
        let _ = states.recv_timeout(left.min(Duration::from_millis(500)));
    }
}

/// `ide-server bridge` on the machine through the master connection, with the app's end of its standard input and
/// output.
fn bridge(connection: &Connection) -> std::io::Result<UnixStream> {
    let script = ide_remote::agent_script(
        "",
        "/bin/sh",
        &["-c".into(), ide_remote::with_server(r#"exec "$_ide_server" bridge"#)],
        &[],
    );
    let (ours, theirs) = UnixStream::pair()?;
    let mut command = connection.command(&script);
    command
        .stdin(Stdio::from(OwnedFd::from(theirs.try_clone()?)))
        .stdout(Stdio::from(OwnedFd::from(theirs)))
        .stderr(Stdio::null());
    ide_process::Supervisor::global()
        .spawn(command, ide_process::Kind::Tool, "ide-server bridge")
        .map_err(std::io::Error::other)?;
    Ok(ours)
}

/// What a server's connection tells the app.
#[derive(Debug, PartialEq)]
pub enum Heard {
    ListChanged,
    /// News of one of the server's add-ons.
    Addon(Box<Event>),
    Ended,
}

/// Hands `tell` what `client` hears that matters to the list or an add-on, on the connection's reader thread.
pub fn listen(client: &Client, tell: impl Fn(Heard) + Send + Sync + 'static) {
    client.on_event(move |event| match event {
        Some(Event::WorkspacesChanged { .. }) => tell(Heard::ListChanged),
        Some(event @ Event::Addon { .. }) => tell(Heard::Addon(Box::new(event))),
        None => tell(Heard::Ended),
        Some(_) => {}
    });
}

pub fn listed(client: &Client) -> Option<WorkspaceList> {
    match client.call(Call::Workspaces, ASK) {
        Ok(Reply::Workspaces(list)) => Some(list),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
