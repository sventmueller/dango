//! The sessions of remote workspaces in the server on their machine (E291, E296): where that machine has
//! `ide-server`, the app reaches it through `ide-server bridge` over the workspace's ssh master connection and starts
//! the session there, in the folder there, so it runs on when the connection or the app goes; elsewhere the session
//! runs through the stand-ins as before (E209), which the tab shows (E434). Only `ide-mirror` writes the copy (E207,
//! E210), and nothing here does.
//!
//! A connection that ends or stops answering is built again with a growing pause, directly where this Mac is paired
//! with the machine, else through the bridge, and the sessions on it are joined again with a whole snapshot; their tabs
//! show meanwhile that the app connects again or is disconnected (E425).

use std::cell::RefCell;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::explain::Explained;
use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_server::Client;
use ide_server::net::Route;
use ide_session::{Launch, LaunchError, SessionId};
use ide_thread::ThreadId;
use ide_ui_agent::{Then, Unreached};
use ide_wire::{Event, SERVER_SESSIONS};

use super::health::Backoff;
use crate::context::AppContext;
use crate::leitstand::Back;

mod direct;
mod reaching;

use reaching::{NoWay, dropped, reach};

/// The app numbers the sessions of remote machines' servers after this, apart from its own server's.
const REMOTE_SESSIONS: u64 = SERVER_SESSIONS << 1;

/// How long a machine without `ide-server` is not asked again.
const MISSING_FOR: Duration = Duration::from_secs(300);

/// The app's id of each session of a machine's server by the id there, which its events name.
type Ids = Arc<Mutex<HashMap<u64, u64>>>;

/// What runs on the machine there: its server answers, its connection was lost and is built again, or it has none,
/// as found at that time.
enum Host {
    /// Connected since `since`, with the pauses before reconnecting as they grew before.
    Connected {
        client: Arc<Client>,
        ids: Ids,
        since: Instant,
        backoff: Backoff,
    },
    Lost {
        ids: Ids,
        backoff: Backoff,
        /// The pause that ends in the next attempt, so one another connection overtook ends in nothing.
        pause: u64,
    },
    Missing(Instant),
}

/// The remote machines' servers by their workspace's stand-ins folder, and their sessions by the app's id with the
/// machine's folder and their number there.
#[derive(Default)]
pub(super) struct Hosts {
    hosts: RefCell<HashMap<PathBuf, Host>>,
    sessions: RefCell<HashMap<SessionId, (PathBuf, u64)>>,
    next: std::cell::Cell<u64>,
    reaching: reaching::Reaching,
}

/// Whether `session` runs in a remote machine's server.
pub(super) fn is_remote(session: SessionId) -> bool {
    session.get() > REMOTE_SESSIONS
}

/// What starts a session in the app's registry, through the stand-ins, where the machine's server does not take it.
pub(super) type Here = Box<dyn FnOnce(Launch, Then<Result<SessionId, LaunchError>>)>;

impl Hosts {
    /// The way to the session there and its id there; a server whose connection is being built again is out of
    /// reach.
    pub(super) fn link(&self, session: SessionId) -> Result<(Arc<Client>, u64), Unreached> {
        let sessions = self.sessions.borrow();
        let (bin, there) = sessions.get(&session).ok_or(Unreached::Gone)?;
        match self.hosts.borrow().get(bin) {
            Some(Host::Connected { client, .. }) if client.is_open() => Ok((Arc::clone(client), *there)),
            _ => Err(Unreached::Unreachable),
        }
    }

    /// The stand-ins folder of the machine whose server runs `session`; `None` for one of the app's own.
    pub(super) fn bin(&self, session: SessionId) -> Option<PathBuf> {
        self.sessions.borrow().get(&session).map(|(bin, _)| bin.clone())
    }

    /// Lets the session go.
    pub(super) fn forget(&self, session: SessionId) {
        let Some((bin, there)) = self.sessions.borrow_mut().remove(&session) else {
            return;
        };
        if let Some(ids) = self.ids(&bin) {
            ids.lock_ignoring_poison().remove(&there);
        }
    }

    /// The machine's server numbers the session `there` now, as it started again.
    pub(super) fn moved(&self, session: SessionId, there: u64) {
        let mut sessions = self.sessions.borrow_mut();
        let Some((bin, _)) = sessions.get(&session) else {
            return;
        };
        let bin = bin.clone();
        let known: Vec<(u64, u64)> = (sessions.iter())
            .filter(|(other, (of, _))| *of == bin && **other != session)
            .map(|(other, (_, number))| (*number, other.get()))
            .chain([(there, session.get())])
            .collect();
        if let Some(ids) = self.ids(&bin) {
            let mut ids = ids.lock_repairing("the numbers of a remote server's sessions", |ids| {
                ids.clear();
                ids.extend(known.iter().copied());
            });
            ids.retain(|_, app| *app != session.get());
            ids.insert(there, session.get());
        }
        if let Some((_, before)) = sessions.get_mut(&session) {
            *before = there;
        }
    }

    fn ids(&self, bin: &Path) -> Option<Ids> {
        match self.hosts.borrow().get(bin)? {
            Host::Connected { ids, .. } | Host::Lost { ids, .. } => Some(Arc::clone(ids)),
            Host::Missing(_) => None,
        }
    }

    /// The sessions on the machine whose stand-ins are in `bin`.
    fn of(&self, bin: &Path) -> Vec<SessionId> {
        (self.sessions.borrow().iter())
            .filter(|(_, (of, _))| of == bin)
            .map(|(session, _)| *session)
            .collect()
    }

    /// The app's id of the session `there` names in the server whose ids are `ids`, numbered on when it is new.
    fn app_id(&self, ids: &Ids, there: u64) -> u64 {
        *ids.lock_ignoring_poison().entry(there).or_insert_with(|| {
            self.next.set(self.next.get() + 1);
            REMOTE_SESSIONS + self.next.get()
        })
    }

    /// What is known of the server of the machine whose stand-ins are in `bin`: its open connection, or that it has
    /// none since lately, unless the last look at the machine found one, as after the app installed it; `None` when it
    /// is to be looked for.
    fn known(&self, bin: &Path, installed: bool) -> Option<Option<(Arc<Client>, Ids)>> {
        match self.hosts.borrow().get(bin) {
            Some(Host::Connected { client, ids, .. }) if client.is_open() => {
                Some(Some((Arc::clone(client), Arc::clone(ids))))
            }
            Some(Host::Missing(since)) if since.elapsed() < MISSING_FOR && !installed => Some(None),
            _ => None,
        }
    }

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
                    back.with(|cx| crate::server_tabs::follow_there(cx, &folder));
                });
                return;
            }
            let Some(Event::SessionFed { id }) = event else {
                return;
            };
            let app = fed_app(&heard, event.as_ref());
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    super::asleep::fed(cx, &Some(folder), id);
                    if let Some(app) = app {
                        super::read(cx, SessionId::new(app));
                    }
                });
            });
        });
        let folder = bin.to_path_buf();
        let _ = back.with(|cx| super::health::follow(cx, &client, move |cx, client| dropped(cx, &folder, &client)));
        let backoff = match self.hosts.borrow_mut().remove(bin) {
            Some(Host::Lost { backoff, .. }) => backoff,
            _ => Backoff::default(),
        };
        self.hosts.borrow_mut().insert(
            bin.to_path_buf(),
            Host::Connected {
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
/// Connecting and starting run off the main thread (E430); `done` hears the session on it.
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
    let installed = ide_ui_remote::remote_of(&launch.folder).is_some_and(|remote| remote.has_server());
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
/// or why there is none where the server is of another version, as the Mac follows the tabs of a remote workspace there (docs/phase-30.md, E440).
pub(crate) fn with_host(
    cx: &AppContext,
    bin: &Path,
    then: impl FnOnce(&AppContext, Result<Arc<Client>, Option<Explained>>) + 'static,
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
pub(crate) fn host_client(cx: &AppContext, bin: &Path) -> Option<Arc<Client>> {
    match cx.server_agents().hosts.hosts.borrow().get(bin) {
        Some(Host::Connected { client, .. }) if client.is_open() => Some(Arc::clone(client)),
        _ => None,
    }
}

/// The open connections to the servers of remote machines.
pub(crate) fn host_clients(cx: &AppContext) -> Vec<Arc<Client>> {
    (cx.server_agents().hosts.hosts.borrow().values())
        .filter_map(|host| match host {
            Host::Connected { client, .. } if client.is_open() => Some(Arc::clone(client)),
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
        let agent = super::routed::agent_of(&self.portable);
        let tab = (self.back)
            .with(|cx| crate::server_tabs::tab_start_there(cx, &client, &self.bin, thread.as_deref(), agent))
            .flatten();
        let (back, bin) = (self.back.clone(), self.bin.clone());
        let then = super::on_main(move |started: super::routed::Started| {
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
                    let _ = self.back.with(|cx| super::catch_up(cx, session));
                    (self.done)(Ok(session));
                }
                (super::calls::Start::There(_) | super::calls::Start::Unclear, _) => {
                    (self.done)(Err(super::routed::unclear_start()));
                }
                (super::calls::Start::Refused(error), _) => (self.done)(Err(error)),
                (super::calls::Start::NotTaken | super::calls::Start::Mismatch, _) => {
                    (self.here)(self.launch, self.done);
                }
            }
        });
        let portable = self.portable.clone();
        let keys = (
            format!("start-{}", ThreadId::new()),
            format!("feed-{}", ThreadId::new()),
        );
        let known = std::collections::HashSet::new();
        let job: super::lane::Job = match tab {
            Some(tab) => {
                let _ = back.with(|cx| crate::server_tabs::begin(cx));
                let then = super::on_main(move |(started, entry): super::tabbed::Tabbed| {
                    back.with(|cx| crate::server_tabs::began_there(cx, &bin, thread, entry.as_ref()));
                    then(started);
                });
                Box::new(move || super::tabbed::start(client, portable, tab, &known, keys, then))
            }
            None => Box::new(move || super::routed::start_there(client, portable, &known, keys, then)),
        };
        if super::lane::alone(job).is_err() {
            ide_core::diag::report("remote server", "no thread could start a session there");
        }
    }
}

/// A connection of its own to the server of the machine whose stand-ins are in `bin`, directly where this Mac is
/// paired with it, else through `ide-server bridge`; the words where the server there is of another version. Blocks for
/// as long as ssh takes, so never on the main thread.
pub(crate) fn connect(
    bin: &Path,
    store: Option<&Arc<dyn ide_secrets::SecretStore>>,
) -> Result<Client, Option<Explained>> {
    connect_pinned(bin, store).map(|(client, _)| client)
}

/// [`connect`], with the SHA-256 in hexadecimal of the certificate the server proved, where the way there was direct.
pub(crate) fn connect_pinned(
    bin: &Path,
    store: Option<&Arc<dyn ide_secrets::SecretStore>>,
) -> Result<(Client, Option<String>), Option<Explained>> {
    let forward = ide_remote::Forward::of(bin).ok_or(None)?;
    let (client, route) = direct::reach(&forward, store, &|| bridge(&forward)).map_err(NoWay::words)?;
    crate::ci_rules::tell(&client);
    let pinned = match (route, store) {
        (Route::Direct(_), Some(store)) => direct::pinned(&forward, store.as_ref()),
        _ => None,
    };
    Ok((client, pinned))
}

/// The app's id of the session a server's `event` says has news, when it is one of `ids`.
fn fed_app(ids: &Ids, event: Option<&Event>) -> Option<u64> {
    let Some(Event::SessionFed { id }) = event else {
        return None;
    };
    ids.lock_ignoring_poison().get(id).copied()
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

/// Has `cx` know `client` as the open connection to the machine whose stand-ins are in `bin`.
#[cfg(test)]
pub(crate) fn connected_in_test(cx: &AppContext, bin: &Path, client: Arc<Client>) {
    let connected = Host::Connected {
        client,
        ids: Ids::default(),
        since: Instant::now(),
        backoff: Backoff::default(),
    };
    (cx.server_agents().hosts.hosts.borrow_mut()).insert(bin.to_path_buf(), connected);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected(hosts: &Hosts, bin: &str, client: &Arc<Client>, ids: &Ids) {
        hosts.hosts.borrow_mut().insert(
            PathBuf::from(bin),
            Host::Connected {
                client: Arc::clone(client),
                ids: Arc::clone(ids),
                since: Instant::now(),
                backoff: Backoff::default(),
            },
        );
    }

    #[test]
    fn only_the_numbers_after_the_own_servers_are_remote_sessions() {
        assert!(!is_remote(SessionId::new(SERVER_SESSIONS + 1)));
        assert!(!is_remote(SessionId::new(REMOTE_SESSIONS)));
        assert!(is_remote(SessionId::new(REMOTE_SESSIONS + 1)));
    }

    #[test]
    fn a_forgotten_session_leaves_its_hosts_ids_and_has_no_way_there_any_more() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("remote-hosts");
        let hosts = Hosts::default();
        let ids: Ids = Arc::new(Mutex::new(HashMap::from([(3, REMOTE_SESSIONS + 1)])));
        connected(&hosts, "/bin-there", &client, &ids);
        let session = SessionId::new(REMOTE_SESSIONS + 1);
        hosts
            .sessions
            .borrow_mut()
            .insert(session, (PathBuf::from("/bin-there"), 3));
        let (linked, there) = hosts.link(session).unwrap();
        assert!(Arc::ptr_eq(&linked, &client));
        assert_eq!(there, 3);
        assert_eq!(hosts.of(Path::new("/bin-there")), vec![session]);
        hosts.forget(session);
        assert!(ids.lock_ignoring_poison().is_empty(), "its events name no tab any more");
        assert_eq!(hosts.link(session).err(), Some(Unreached::Gone));
    }

    #[test]
    fn a_session_on_a_lost_connection_is_out_of_reach_and_keeps_its_tab_when_the_server_numbers_it_anew() {
        let hosts = Hosts::default();
        let ids: Ids = Arc::new(Mutex::new(HashMap::from([(3, REMOTE_SESSIONS + 1)])));
        hosts.hosts.borrow_mut().insert(
            PathBuf::from("/lost"),
            Host::Lost {
                ids: Arc::clone(&ids),
                backoff: Backoff::default(),
                pause: 0,
            },
        );
        let session = SessionId::new(REMOTE_SESSIONS + 1);
        hosts.sessions.borrow_mut().insert(session, (PathBuf::from("/lost"), 3));
        assert_eq!(hosts.link(session).err(), Some(Unreached::Unreachable));
        hosts.moved(session, 8);
        assert_eq!(
            fed_app(&ids, Some(&Event::SessionFed { id: 8 })),
            Some(REMOTE_SESSIONS + 1),
            "the news under its new number reach the same tab"
        );
        assert_eq!(fed_app(&ids, Some(&Event::SessionFed { id: 3 })), None);
        assert!(hosts.known(Path::new("/lost"), false).is_none(), "looked for again");
    }

    #[test]
    fn a_session_there_keeps_its_number_and_a_new_one_counts_on() {
        let hosts = Hosts::default();
        let (first, second): (Ids, Ids) = (Arc::default(), Arc::default());
        assert_eq!(hosts.app_id(&first, 40), REMOTE_SESSIONS + 1);
        assert_eq!(hosts.app_id(&first, 40), REMOTE_SESSIONS + 1, "joined again");
        assert_eq!(hosts.app_id(&first, 41), REMOTE_SESSIONS + 2);
        assert_eq!(
            hosts.app_id(&second, 40),
            REMOTE_SESSIONS + 3,
            "another machine's session of the same number is another tab"
        );
        assert_eq!(first.lock_ignoring_poison().get(&41), Some(&(REMOTE_SESSIONS + 2)));
    }

    #[test]
    fn only_news_of_a_known_session_reaches_its_tab() {
        let ids: Ids = Arc::new(Mutex::new(HashMap::from([(3, REMOTE_SESSIONS + 1)])));
        assert_eq!(
            fed_app(&ids, Some(&Event::SessionFed { id: 3 })),
            Some(REMOTE_SESSIONS + 1)
        );
        assert_eq!(fed_app(&ids, Some(&Event::SessionFed { id: 4 })), None);
        assert_eq!(fed_app(&ids, Some(&Event::Ending)), None);
        assert_eq!(fed_app(&ids, None), None);
    }

    #[test]
    fn an_open_server_is_reused_and_a_missing_one_is_asked_again_only_after_a_while() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("remote-known");
        let hosts = Hosts::default();
        let (open, recent, old) = (Path::new("/open"), Path::new("/recent"), Path::new("/old"));
        let ids: Ids = Arc::default();
        connected(&hosts, "/open", &client, &ids);
        hosts
            .hosts
            .borrow_mut()
            .insert(recent.to_path_buf(), Host::Missing(Instant::now()));
        let (reused, reused_ids) = hosts.known(open, false).flatten().expect("the open connection");
        assert!(Arc::ptr_eq(&reused, &client) && Arc::ptr_eq(&reused_ids, &ids));
        assert!(
            matches!(hosts.known(recent, false), Some(None)),
            "not asked again so soon"
        );
        assert!(
            hosts.known(recent, true).is_none(),
            "looked for again once the app installed one"
        );
        assert!(hosts.known(Path::new("/unknown"), false).is_none(), "never looked for");
        if let Some(since) = Instant::now().checked_sub(MISSING_FOR + Duration::from_secs(1)) {
            hosts.hosts.borrow_mut().insert(old.to_path_buf(), Host::Missing(since));
            assert!(hosts.known(old, false).is_none(), "looked for again");
        }
    }
}
