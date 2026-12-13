//! The sessions of remote workspaces in the server on their machine (E291, E296): where that machine has
//! `ide-server`, the app reaches it through `ide-server bridge` over the workspace's ssh master connection and starts
//! the session there, in the folder there, so it runs on when the connection or the app goes; elsewhere the session
//! runs through the stand-ins as before (E209). Only `ide-mirror` writes the copy (E207, E210), and nothing here does.

use std::cell::RefCell;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_server::Client;
use ide_server::net::Route;
use ide_session::{Launch, LaunchError, SessionId};
use ide_wire::{Call, Event, SERVER_SESSIONS};

use crate::leitstand::Back;

mod direct;

/// The app numbers the sessions of remote machines' servers after this, apart from its own server's.
const REMOTE_SESSIONS: u64 = SERVER_SESSIONS << 1;

/// How long a machine without `ide-server` is not asked again.
const MISSING_FOR: Duration = Duration::from_secs(300);

/// The app's id of each session of a machine's server by the id there, which its events name.
type Ids = Arc<Mutex<HashMap<u64, u64>>>;

/// What runs on the machine there: its server answers, or it has none, as found at that time.
enum Host {
    Connected { client: Arc<Client>, ids: Ids },
    Missing(Instant),
}

/// The remote machines' servers by their workspace's stand-ins folder, and their sessions by the app's id.
#[derive(Default)]
pub(super) struct Hosts {
    hosts: RefCell<HashMap<PathBuf, Host>>,
    sessions: RefCell<HashMap<SessionId, (Arc<Client>, u64)>>,
    next: std::cell::Cell<u64>,
}

/// Whether `session` runs in a remote machine's server.
pub(super) fn is_remote(session: SessionId) -> bool {
    session.get() > REMOTE_SESSIONS
}

impl Hosts {
    /// The way to the session there and its id there.
    pub(super) fn link(&self, session: SessionId) -> Option<(Arc<Client>, u64)> {
        let sessions = self.sessions.borrow();
        let (client, id) = sessions.get(&session)?;
        client.is_open().then(|| (Arc::clone(client), *id))
    }

    /// Lets the session go, returning the way to end it there.
    pub(super) fn forget(&self, session: SessionId) -> Option<(Arc<Client>, u64)> {
        let (client, id) = self.sessions.borrow_mut().remove(&session)?;
        if let Some(Host::Connected { ids, .. }) = (self.hosts.borrow().values())
            .find(|host| matches!(host, Host::Connected { client: known, .. } if Arc::ptr_eq(known, &client)))
        {
            ids.lock_ignoring_poison().remove(&id);
        }
        Some((client, id))
    }

    /// Starts `launch`, whose folder is a remote workspace's with its stand-ins in `bin`, in the server there, or
    /// joins the session there its `resume` names; `None` where that machine has no server, so the stand-ins take it.
    pub(super) fn start(&self, launch: &Launch, bin: &Path, back: &Back) -> Option<Result<SessionId, LaunchError>> {
        let map = ide_remote::registry::path_map(&launch.folder)?;
        let portable = launch.portable_there(&map)?;
        let installed = ide_ui_remote::remote_of(&launch.folder).is_some_and(|remote| remote.has_server());
        let (client, ids) = self.host(bin, installed, back)?;
        let there = match portable
            .resume
            .as_deref()
            .and_then(|resume| super::running(&client, resume))
        {
            Some(found) => found.get(),
            None => {
                let text = serde_json::to_string(&portable).ok()?;
                let started: Result<u64, LaunchError> =
                    super::answer(client.call(Call::StartSession(text), super::ASK))?;
                match started {
                    Ok(id) => id,
                    Err(error) => return Some(Err(error)),
                }
            }
        };
        let session = SessionId::new(self.app_id(&ids, there));
        self.sessions.borrow_mut().insert(session, (client, there));
        Some(Ok(session))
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
            Some(Host::Connected { client, ids }) if client.is_open() => {
                Some(Some((Arc::clone(client), Arc::clone(ids))))
            }
            Some(Host::Missing(since)) if since.elapsed() < MISSING_FOR && !installed => Some(None),
            _ => None,
        }
    }

    /// The connection to the server of the machine whose stand-ins are in `bin`, made when there is none.
    fn host(&self, bin: &Path, installed: bool, back: &Back) -> Option<(Arc<Client>, Ids)> {
        if let Some(known) = self.known(bin, installed) {
            return known;
        }
        let mut hosts = self.hosts.borrow_mut();
        let ids: Ids = Arc::default();
        let forward = ide_remote::Forward::of(bin)?;
        let store = back.with(|cx| cx.secrets().store());
        let Some((client, route)) = direct::reach(&forward, store.as_ref(), &|| bridge(&forward)) else {
            hosts.insert(bin.to_path_buf(), Host::Missing(Instant::now()));
            return None;
        };
        let (heard, back) = (Arc::clone(&ids), back.clone());
        client.on_event(move |event| {
            let Some(app) = fed_app(&heard, event.as_ref()) else {
                return;
            };
            let back = back.clone();
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| super::fed(cx, app));
            });
        });
        let client = Arc::new(client);
        if let (Route::Bridge, Some(store)) = (route, store) {
            direct::pair_for_later(Arc::clone(&client), &forward, store);
        }
        hosts.insert(
            bin.to_path_buf(),
            Host::Connected {
                client: Arc::clone(&client),
                ids: Arc::clone(&ids),
            },
        );
        Some((client, ids))
    }
}

/// A connection of its own to the server of the machine whose stand-ins are in `bin`, directly where this Mac is
/// paired with it, else through `ide-server bridge`; `None` where the machine has none. Blocks for as long as ssh
/// takes, so never on the main thread.
pub(crate) fn connect(bin: &Path, store: Option<&Arc<dyn ide_secrets::SecretStore>>) -> Option<Client> {
    let forward = ide_remote::Forward::of(bin)?;
    direct::reach(&forward, store, &|| bridge(&forward)).map(|(client, _)| client)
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

#[cfg(test)]
mod tests {
    use super::*;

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
        hosts.hosts.borrow_mut().insert(
            PathBuf::from("/bin-there"),
            Host::Connected {
                client: Arc::clone(&client),
                ids: Arc::clone(&ids),
            },
        );
        let session = SessionId::new(REMOTE_SESSIONS + 1);
        hosts.sessions.borrow_mut().insert(session, (Arc::clone(&client), 3));
        let (linked, there) = hosts.link(session).unwrap();
        assert!(Arc::ptr_eq(&linked, &client));
        assert_eq!(there, 3);
        let (_, forgotten) = hosts.forget(session).unwrap();
        assert_eq!(forgotten, 3);
        assert!(ids.lock_ignoring_poison().is_empty(), "its events name no tab any more");
        assert!(hosts.link(session).is_none());
        assert!(hosts.forget(session).is_none());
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
        assert_eq!(fed_app(&ids, Some(&Event::TabsPending)), None);
        assert_eq!(fed_app(&ids, None), None);
    }

    #[test]
    fn an_open_server_is_reused_and_a_missing_one_is_asked_again_only_after_a_while() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("remote-known");
        let hosts = Hosts::default();
        let (open, recent, old) = (Path::new("/open"), Path::new("/recent"), Path::new("/old"));
        let ids: Ids = Arc::default();
        hosts.hosts.borrow_mut().insert(
            open.to_path_buf(),
            Host::Connected {
                client: Arc::clone(&client),
                ids: Arc::clone(&ids),
            },
        );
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
