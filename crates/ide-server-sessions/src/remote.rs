//! The sessions of remote workspaces in the server on their machine (E291, E296): where that machine has
//! `ide-server`, the app reaches it through `ide-server bridge` over the workspace's ssh master connection and starts
//! the session there, in the folder there, so it runs on when the connection or the app goes; elsewhere the session
//! runs through the stand-ins as before (E209), which the tab shows (E434). Only `ide-mirror` writes the copy (E207,
//! E210), and nothing here does.
//!
//! A connection that ends or stops answering is built again with a growing pause, directly where this Mac is paired
//! with the machine, else through the bridge, and the sessions on it are joined again with a whole snapshot; their tabs
//! show meanwhile that the app connects again or is disconnected (E425).

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use ide_agent_host::reach::Then;
use ide_core::explain::Explained;
use ide_server_client::Client;
use ide_server_net::Route;
use ide_session::{Launch, LaunchError, SessionId};
use ide_wire::Event;

use super::backoff::Backoff;
use super::hop::on_main;
use super::hosts::{Hosts, Ids, Machine, NoWay, fed_app};
use super::tabbed::{open_refused, opened_by, start_keys};
use crate::{Back, Greeting, Host};

mod direct;
mod reaching;

use reaching::{dropped, reach};

/// What starts a session in the app's registry, through the stand-ins, where the machine's server does not take it.
pub(super) type Here = Box<dyn FnOnce(Launch, Then<Result<SessionId, LaunchError>>)>;

impl Hosts {
    /// Takes `client`, the new connection to the server of the machine whose stand-ins are in `bin`, keeping the ids
    /// of the sessions there; its events reach the tabs, and its end builds it again.
    fn install(&self, back: &Back, bin: &Path, client: Client) -> (Arc<Client>, Ids) {
        let ids = self.ids(bin).unwrap_or_default();
        let (heard, events, folder) = (Arc::clone(&ids), back.clone(), bin.to_path_buf());
        let client = Arc::new(client);
        let link = Arc::downgrade(&client);
        client.on_event(move |event| {
            let (back, folder, link) = (events.clone(), folder.clone(), link.clone());
            if event.is_none() {
                ide_core::main_thread::main_soon(move || {
                    back.with(|cx| {
                        if let Some(client) = link.upgrade() {
                            dropped(cx, &folder, &client);
                        }
                    });
                });
                return;
            }
            if let Some(Event::TabsChanged { .. }) = event.as_ref() {
                ide_core::main_thread::main_soon(move || {
                    back.with(|cx| cx.follow_there(&folder));
                });
                return;
            }
            let event = match event {
                Some(Event::Addon { addon, event }) => {
                    ide_core::main_thread::main_soon(move || {
                        back.with(|cx| cx.told_there(&addon, &event));
                    });
                    return;
                }
                event => event,
            };
            let Some(Event::SessionFed { id }) = event else {
                return;
            };
            let app = fed_app(&heard, event.as_ref());
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    super::resting::fed(cx, &Some(folder), id);
                    if let Some(app) = app {
                        super::following::read(cx, SessionId::new(app));
                    }
                });
            });
        });
        let (asked, folder, link) = (back.clone(), bin.to_path_buf(), Arc::downgrade(&client));
        client.on_question(move |question| {
            let (back, folder, link) = (asked.clone(), folder.clone(), link.clone());
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    if let Some(client) = link.upgrade() {
                        cx.asked_there(&folder, &client, question);
                    }
                });
            });
        });
        let folder = bin.to_path_buf();
        let _ = back.with(|cx| super::health::follow(cx, &client, move |cx, client| dropped(cx, &folder, &client)));
        let backoff = match self.hosts.borrow_mut().remove(bin) {
            Some(Machine::Lost { backoff, .. }) => backoff,
            _ => Backoff::default(),
        };
        self.hosts.borrow_mut().insert(
            bin.to_path_buf(),
            Machine::Connected {
                client: Arc::clone(&client),
                ids: Arc::clone(&ids),
                since: Instant::now(),
                backoff,
            },
        );
        (client, ids)
    }
}

/// Starts `launch`, whose folder is a remote workspace's with its stand-ins in `bin`, in the server there, or joins
/// the session there its `resume` names; `here` starts it through the stand-ins where that machine has no server.
/// Connecting and starting run off the main thread; `done` hears the session on it.
pub(super) fn start_then(
    back: &Back,
    launch: Launch,
    bin: &Path,
    done: Then<Result<SessionId, LaunchError>>,
    here: Here,
) {
    let Some(portable) = ide_remote::registry::path_map(&launch.folder).and_then(|map| launch.portable_there(&map))
    else {
        return here(launch, done);
    };
    let Some(agents) = back.with(|cx| Rc::clone(cx.server_agents())) else {
        return done(Err(LaunchError::Start(String::new())));
    };
    let installed = back.with(|cx| cx.server_installed(&launch.folder)) == Some(true);
    let start = Start {
        back: back.clone(),
        bin: bin.to_path_buf(),
        launch,
        portable,
        done,
        here,
    };
    match agents.hosts.known(bin, installed) {
        Some(Some((client, ids))) => start.on(client, ids),
        Some(None) => (start.here)(start.launch, start.done),
        None => start.connect(),
    }
}

/// A start in a remote machine's server under way.
struct Start {
    back: Back,
    bin: PathBuf,
    launch: Launch,
    portable: ide_session::PortableLaunch,
    done: Then<Result<SessionId, LaunchError>>,
    here: Here,
}

/// Runs `then` with the connection to the server of the machine whose stand-ins are in `bin`, made where none is open,
/// or why there is none where the server is of another version, as the Mac follows the tabs of a remote workspace
/// there.
pub fn with_host(
    cx: &dyn Host,
    bin: &Path,
    then: impl FnOnce(&dyn Host, Result<Arc<Client>, Option<Explained>>) + 'static,
) {
    let back = cx.back();
    let found = back.clone();
    reach(
        &back,
        bin,
        false,
        Box::new(move |reached| {
            let _ = found.with(|cx| then(cx, reached.map(|(client, _)| client).map_err(NoWay::words)));
        }),
    );
}

/// The open connection to the server of the machine whose stand-ins are in `bin`.
pub fn host_client(cx: &dyn Host, bin: &Path) -> Option<Arc<Client>> {
    cx.server_agents().hosts.client(bin)
}

/// The open connections to the servers of remote machines.
pub fn host_clients(cx: &dyn Host) -> Vec<Arc<Client>> {
    (cx.server_agents().hosts.hosts.borrow().values())
        .filter_map(|host| match host {
            Machine::Connected { client, .. } if client.is_open() => Some(Arc::clone(client)),
            _ => None,
        })
        .collect()
}

impl Start {
    /// Connects to the machine's server off the main thread, then starts there.
    fn connect(self) {
        let back = self.back.clone();
        let bin = self.bin.clone();
        reach(
            &back,
            &bin,
            true,
            Box::new(move |reached| match reached {
                Ok((client, ids)) => self.on(client, ids),
                Err(NoWay::Missing) => (self.here)(self.launch, self.done),
                // The session may run in it, which must not start a second time.
                Err(NoWay::OtherVersion(why)) => (self.done)(Err(LaunchError::Start(why.0))),
            }),
        );
    }

    /// Starts in the server `client` reaches, whose sessions' ids are `ids`, off the main thread; through the stand-ins
    /// where it runs no sessions.
    fn on(self, client: Arc<Client>, ids: Ids) {
        if !client.can(ide_wire::capability::SESSIONS) {
            return (self.here)(self.launch, self.done);
        }
        let thread = self.launch.thread.as_ref().map(|thread| thread.id().to_string());
        let agent = super::starts::agent_of(&self.portable);
        let tab = (self.back)
            .with(|cx| cx.tab_start_there(&client, &self.bin, thread.as_deref(), agent))
            .flatten();
        let (back, bin) = (self.back.clone(), self.bin.clone());
        let then = on_main(move |started: super::starts::Started| {
            let Some(agents) = self.back.with(|cx| Rc::clone(cx.server_agents())) else {
                return;
            };
            match started {
                (super::calls::Start::There(there), Some(Ok((opened, kind, learned)))) => {
                    let session = SessionId::new(agents.hosts.app_id(&ids, there));
                    agents
                        .hosts
                        .sessions
                        .borrow_mut()
                        .insert(session, (self.bin.clone(), there));
                    (agents.mirrors).insert(session, super::mirror::Mirror::prepared(opened, kind, learned));
                    let _ = self.back.with(|cx| super::following::catch_up(cx, session));
                    (self.done)(Ok(session));
                }
                (super::calls::Start::There(_) | super::calls::Start::Unclear, _) => {
                    (self.done)(Err(super::starts::unclear_start()));
                }
                (super::calls::Start::Refused(error), _) => (self.done)(Err(error)),
                (super::calls::Start::NotTaken | super::calls::Start::Mismatch, _) => {
                    (self.here)(self.launch, self.done);
                }
            }
        });
        let portable = self.portable.clone();
        let keys = start_keys(&back, thread.as_deref(), tab.as_ref());
        let known = std::collections::HashSet::new();
        let job: super::lane::Job = match tab {
            Some(tab) => {
                let _ = back.with(|cx| cx.begin());
                let opened = opened_by(thread.as_deref(), &tab);
                let then = on_main(move |(started, entry): super::tabbed::Tabbed| {
                    back.with(|cx| {
                        if let Some(local) = opened.filter(|_| open_refused(&started, entry.as_ref())) {
                            cx.open_refused(&local);
                        }
                        cx.began_there(&bin, thread, entry.as_ref());
                    });
                    then(started);
                });
                Box::new(move || super::tabbed::start(client, portable, tab, &known, keys, then))
            }
            None => Box::new(move || super::starts::start_there(client, portable, &known, keys, then)),
        };
        if super::lane::alone(job).is_err() {
            ide_core::diag::report("remote server", "no thread could start a session there");
        }
    }
}

/// A connection of its own to the server of the machine whose stand-ins are in `bin`, directly where this Mac is
/// paired with it, else through `ide-server bridge`, told `greet` first; the words where the server there is of another version. Blocks for
/// as long as ssh takes, so never on the main thread.
pub fn connect(
    bin: &Path,
    store: Option<&Arc<dyn ide_secrets::SecretStore>>,
    greet: Greeting,
) -> Result<Client, Option<Explained>> {
    connect_pinned(bin, store, greet).map(|(client, _)| client)
}

/// [`connect`], with the SHA-256 in hexadecimal of the certificate the server proved, where the way there was direct.
pub fn connect_pinned(
    bin: &Path,
    store: Option<&Arc<dyn ide_secrets::SecretStore>>,
    greet: Greeting,
) -> Result<(Client, Option<String>), Option<Explained>> {
    let forward = ide_remote::Forward::of(bin).ok_or(None)?;
    let (client, route) = direct::reach(&forward, store, &|| bridge(&forward)).map_err(NoWay::words)?;
    greet(&client);
    let pinned = match (route, store) {
        (Route::Direct(_), Some(store)) => direct::pinned(&forward, store.as_ref()),
        _ => None,
    };
    Ok((client, pinned))
}

/// `ide-server bridge` on the machine there through the master connection, with the app's end of its standard input
/// and output, which the handshake then runs over; fails when the connection is not open.
fn bridge(forward: &ide_remote::Forward) -> std::io::Result<UnixStream> {
    let script = ide_remote::agent_script(
        "",
        "/bin/sh",
        &["-c".into(), ide_remote::with_server(r#"exec "$_ide_server" bridge"#)],
        &[],
    );
    let (ours, theirs) = UnixStream::pair()?;
    let mut command = forward.command(&script);
    command
        .stdin(Stdio::from(OwnedFd::from(theirs.try_clone()?)))
        .stdout(Stdio::from(OwnedFd::from(theirs)))
        .stderr(Stdio::null());
    ide_process::Supervisor::global()
        .spawn(command, ide_process::Kind::Tool, "ide-server bridge")
        .map_err(std::io::Error::other)?;
    Ok(ours)
}

#[cfg(any(test, feature = "testing"))]
pub fn connected_in_test(cx: &dyn Host, bin: &Path, client: Arc<Client>) {
    let connected = Machine::Connected {
        client,
        ids: Ids::default(),
        since: Instant::now(),
        backoff: Backoff::default(),
    };
    (cx.server_agents().hosts.hosts.borrow_mut()).insert(bin.to_path_buf(), connected);
}
