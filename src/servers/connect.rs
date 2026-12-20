//! Reaching an added server, off the main thread: the ssh connection to its machine, the server installed there where
//! the machine has none and the app carries one for it, and a connection to that server through `ide-server bridge`
//! over ssh, whose list changes the app then hears of.

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ide_core::explain::{Explain, Explained};
use ide_remote::{Connection, State};
use ide_server::{Client, ConnectError};
use ide_wire::{Behind, ClientKind, Event, capability};
use splat_i18n::t;

use super::{Lost, Mismatch};
use crate::leitstand::Back;

/// How long a call to an added server may take.
pub(super) const ASK: Duration = Duration::from_secs(20);
/// How long ssh may take to connect, questions answered from the keychain included.
const CONNECTING: Duration = Duration::from_secs(60);
/// How long the app waits before it tries a server again whose connection ended.
pub(super) const AGAIN: Duration = Duration::from_secs(30);

/// Connects server `key` through `connection` in the background and tells the app on the main thread.
pub(super) fn start(back: Back, key: String, connection: Arc<Connection>) {
    let spawned = ide_ui_common::util::spawn("server-attach", move || {
        let reached = reach(&connection).map(|client| hear(client, &back, &key));
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| super::reached(cx, &key, reached.map(Arc::new)));
        });
    });
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot connect an added server: {}", error.0));
    }
}

/// The server through `connection`, opened, installed and bridged; what went wrong otherwise. One the app installed
/// before an update gives way to the app's own, where nothing runs in it.
fn reach(connection: &Arc<Connection>) -> Result<Client, Lost> {
    opened(connection)?;
    let found = connection.probe(&[]).server;
    let identity = ide_core::identity();
    if found.server.is_none() || found.wants_update(&identity.version) {
        let installed = carried(found.arch).and_then(|program| {
            ide_remote::server::install(connection, &program, &identity.bundle_id, &identity.version)
                .map_err(not_installed)
        });
        match installed {
            Err(why) if found.server.is_some() => ide_core::diag::report("updating an added server", why.0),
            installed => drop(installed?),
        }
    }
    let connect = || Client::reach(|| bridge(connection), ClientKind::Bridge, ide_product::VERSION);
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
fn carried(arch: Option<&str>) -> Result<std::path::PathBuf, Explained> {
    let arch = arch.ok_or_else(|| said(t("Für diesen Rechner gibt es keinen Server.")))?;
    ide_ui_remote::carried_server(arch).ok_or_else(|| said(t("Diese App bringt keinen Server für den Rechner mit.")))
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
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    ListChanged,
    Ended,
}

/// Has `client` tell the app when the list of server `key` changed or the connection ended, after which the app tries
/// again a while later.
fn hear(client: Client, back: &Back, key: &str) -> Client {
    let (back, key) = (back.clone(), key.to_owned());
    listen(&client, move |heard| {
        let (back, key) = (back.clone(), key.clone());
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| match heard {
                Heard::ListChanged => super::read(cx, &key),
                Heard::Ended => super::reached(cx, &key, Err(said(t("Die Verbindung wurde getrennt.")).into())),
            });
        });
    });
    client
}

/// Hands `tell` what `client` hears that matters to the list, on the connection's reader thread.
fn listen(client: &Client, tell: impl Fn(Heard) + Send + Sync + 'static) {
    client.on_event(move |event| match event {
        Some(Event::WorkspacesChanged { .. }) => tell(Heard::ListChanged),
        None => tell(Heard::Ended),
        Some(_) => {}
    });
}

#[cfg(test)]
mod tests;
