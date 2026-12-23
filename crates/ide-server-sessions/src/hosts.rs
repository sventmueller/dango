//! The servers of remote workspaces' machines as the app knows them, the sessions it numbers there, and who waits for a
//! machine that is being reached.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_agent_host::reach::{Link, Unreached};
use ide_core::explain::Explained;
use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_server_client::Client;
use ide_session::SessionId;
use ide_wire::{Event, SERVER_SESSIONS};

use super::backoff::Backoff;

/// The app numbers the sessions of remote machines' servers after this, apart from its own server's.
pub(super) const REMOTE_SESSIONS: u64 = SERVER_SESSIONS << 1;

/// How long a machine without `ide-server` is not asked again.
const MISSING_FOR: Duration = Duration::from_secs(300);

/// The app's id of each session of a machine's server by the id there, which its events name.
pub(super) type Ids = Arc<Mutex<HashMap<u64, u64>>>;

/// What runs on the machine there: its server answers, its connection was lost and is built again, or it has none,
/// as found at that time.
pub(super) enum Machine {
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
    pub(super) hosts: RefCell<HashMap<PathBuf, Machine>>,
    pub(super) sessions: RefCell<HashMap<SessionId, (PathBuf, u64)>>,
    next: Cell<u64>,
    pub(super) reaching: Reaching,
}

/// Whether `session` runs in a remote machine's server.
pub(super) fn is_remote(session: SessionId) -> bool {
    session.get() > REMOTE_SESSIONS
}

impl Hosts {
    /// The way to the session there and its id there; a server whose connection is being built again is out of
    /// reach.
    pub(super) fn link(&self, session: SessionId) -> Result<(Arc<Client>, u64), Unreached> {
        let sessions = self.sessions.borrow();
        let (bin, there) = sessions.get(&session).ok_or(Unreached::Gone)?;
        match self.hosts.borrow().get(bin) {
            Some(Machine::Connected { client, .. }) if client.is_open() => Ok((Arc::clone(client), *there)),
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

    pub(super) fn ids(&self, bin: &Path) -> Option<Ids> {
        match self.hosts.borrow().get(bin)? {
            Machine::Connected { ids, .. } | Machine::Lost { ids, .. } => Some(Arc::clone(ids)),
            Machine::Missing(_) => None,
        }
    }

    /// The sessions on the machine whose stand-ins are in `bin`.
    pub(super) fn of(&self, bin: &Path) -> Vec<SessionId> {
        (self.sessions.borrow().iter())
            .filter(|(_, (of, _))| of == bin)
            .map(|(session, _)| *session)
            .collect()
    }

    /// The app's id of the session `there` names in the server whose ids are `ids`, numbered on when it is new.
    pub(super) fn app_id(&self, ids: &Ids, there: u64) -> u64 {
        *ids.lock_ignoring_poison().entry(there).or_insert_with(|| {
            self.next.set(self.next.get() + 1);
            REMOTE_SESSIONS + self.next.get()
        })
    }

    /// What is known of the server of the machine whose stand-ins are in `bin`: its open connection, or that it has
    /// none since lately, unless the last look at the machine found one, as after the app installed it; `None` when it
    /// is to be looked for.
    pub(super) fn known(&self, bin: &Path, installed: bool) -> Option<Option<(Arc<Client>, Ids)>> {
        match self.hosts.borrow().get(bin) {
            Some(Machine::Connected { client, ids, .. }) if client.is_open() => {
                Some(Some((Arc::clone(client), Arc::clone(ids))))
            }
            Some(Machine::Missing(since)) if since.elapsed() < MISSING_FOR && !installed => Some(None),
            _ => None,
        }
    }

    /// The open connection to the server of the machine whose stand-ins are in `bin`.
    pub(super) fn client(&self, bin: &Path) -> Option<Arc<Client>> {
        match self.hosts.borrow().get(bin) {
            Some(Machine::Connected { client, .. }) if client.is_open() => Some(Arc::clone(client)),
            _ => None,
        }
    }
}

/// The app's id of the session a server's `event` says has news, when it is one of `ids`.
pub(super) fn fed_app(ids: &Ids, event: Option<&Event>) -> Option<u64> {
    let Some(Event::SessionFed { id }) = event else {
        return None;
    };
    ids.lock_ignoring_poison().get(id).copied()
}

/// Why no connection to a machine's server came about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NoWay {
    /// It has none that answers.
    Missing,
    /// It is of another version and the words say which side has to be updated; a session may run in it.
    OtherVersion(Explained),
}

impl NoWay {
    pub(super) fn link(self) -> Link {
        match self {
            NoWay::Missing => Link::Lost,
            NoWay::OtherVersion(why) => Link::Mismatch(why),
        }
    }

    pub(super) fn words(self) -> Option<Explained> {
        match self {
            NoWay::Missing => None,
            NoWay::OtherVersion(why) => Some(why),
        }
    }
}

/// What hears the connection to a machine's server with the ids of its sessions, or why there is none.
pub(super) type Reached = Box<dyn FnOnce(Result<(Arc<Client>, Ids), NoWay>)>;

/// An attempt under way.
#[derive(Default)]
struct Attempt {
    waiting: Vec<Reached>,
    /// Whether it is the one after a pause, so another pause follows where it fails.
    paused: bool,
}

/// What an attempt that is over asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum After {
    Nothing,
    /// The sessions of the connection before are joined again.
    Rejoin,
    /// The next attempt follows a pause.
    Pause,
}

/// The machines being reached, by their stand-ins folder.
#[derive(Default)]
pub(super) struct Reaching {
    attempts: RefCell<HashMap<PathBuf, Attempt>>,
    /// Counts the pauses.
    pub(super) pauses: Cell<u64>,
}

impl Reaching {
    /// Has `waits` hear of the attempt at `bin`, or with none that of the pause take part in it; whether it is to start
    /// now, as none is under way.
    pub(super) fn join(&self, bin: &Path, waits: Option<Reached>) -> bool {
        let mut attempts = self.attempts.borrow_mut();
        let starts = !attempts.contains_key(bin);
        let attempt = attempts.entry(bin.to_path_buf()).or_default();
        match waits {
            Some(waits) => attempt.waiting.push(waits),
            None => attempt.paused = true,
        }
        starts
    }
}

impl Hosts {
    /// The attempt at `bin` is over, with a connection or without one for `failed`: who waited for it and what the
    /// machine's sessions need now. A lost connection that did not come back stays lost, as its sessions wait for the
    /// next attempt.
    pub(super) fn over(&self, bin: &Path, failed: Option<&NoWay>) -> Option<(Vec<Reached>, After)> {
        let attempt = self.reaching.attempts.borrow_mut().remove(bin)?;
        let mut hosts = self.hosts.borrow_mut();
        let after = match (failed, hosts.get(bin)) {
            (None, Some(Machine::Lost { .. } | Machine::Connected { .. })) => After::Rejoin,
            (Some(_), Some(Machine::Lost { .. })) if attempt.paused => After::Pause,
            (Some(NoWay::Missing), None | Some(Machine::Missing(_))) => {
                hosts.insert(bin.to_path_buf(), Machine::Missing(Instant::now()));
                After::Nothing
            }
            _ => After::Nothing,
        };
        Some((attempt.waiting, after))
    }

    /// The next pause of the lost connection to `bin` and its number.
    pub(super) fn pause(&self, bin: &Path) -> Option<(Duration, u64)> {
        match self.hosts.borrow_mut().get_mut(bin)? {
            Machine::Lost { backoff, pause, .. } => {
                let pauses = &self.reaching.pauses;
                pauses.set(pauses.get() + 1);
                *pause = pauses.get();
                Some((backoff.next_pause(), *pause))
            }
            _ => None,
        }
    }

    /// Whether the connection to `bin` is still lost since the pause numbered `round` began.
    pub(super) fn is_due(&self, bin: &Path, round: u64) -> bool {
        matches!(self.hosts.borrow().get(bin), Some(Machine::Lost { pause, .. }) if *pause == round)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn connected(hosts: &Hosts, bin: &str, client: &Arc<Client>, ids: &Ids) {
        hosts.hosts.borrow_mut().insert(
            PathBuf::from(bin),
            Machine::Connected {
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
        let (_dir, _hub, client) = crate::testing::served("remote-hosts");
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
            Machine::Lost {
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
        let (_dir, _hub, client) = crate::testing::served("remote-known");
        let hosts = Hosts::default();
        let (open, recent, old) = (Path::new("/open"), Path::new("/recent"), Path::new("/old"));
        let ids: Ids = Arc::default();
        connected(&hosts, "/open", &client, &ids);
        hosts
            .hosts
            .borrow_mut()
            .insert(recent.to_path_buf(), Machine::Missing(Instant::now()));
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
            hosts
                .hosts
                .borrow_mut()
                .insert(old.to_path_buf(), Machine::Missing(since));
            assert!(hosts.known(old, false).is_none(), "looked for again");
        }
    }

    pub(crate) const THERE: &str = "/bin-there";

    /// The machines as the app knows them once the connection to one was lost.
    pub(crate) fn lost() -> Hosts {
        let hosts = Hosts::default();
        let lost = Machine::Lost {
            ids: Arc::default(),
            backoff: Backoff::default(),
            pause: 0,
        };
        hosts.hosts.borrow_mut().insert(THERE.into(), lost);
        hosts
    }

    fn waits() -> Option<Reached> {
        Some(Box::new(drop))
    }

    fn after(hosts: &Hosts, failed: Option<&NoWay>) -> (usize, After) {
        let (waiting, after) = hosts.over(Path::new(THERE), failed).expect("an attempt");
        (waiting.len(), after)
    }

    #[test]
    fn a_start_that_connects_while_the_connection_is_lost_joins_its_sessions_again() {
        let (hosts, bin) = (lost(), Path::new(THERE));
        let (_, round) = hosts.pause(bin).unwrap();
        assert!(hosts.reaching.join(bin, waits()), "the first starts it");
        assert!(!hosts.reaching.join(bin, waits()), "one attempt for all");
        assert_eq!(after(&hosts, None), (2, After::Rejoin));
        assert!(hosts.over(bin, None).is_none());
        let (_dir, _hub, client) = crate::testing::served("reaching-joined");
        let connected = Machine::Connected {
            client,
            ids: Arc::default(),
            since: Instant::now(),
            backoff: Backoff::default(),
        };
        hosts.hosts.borrow_mut().insert(THERE.into(), connected);
        assert!(!hosts.is_due(bin, round), "the pause that still runs ends in nothing");
    }

    #[test]
    fn an_attempt_that_failed_leaves_a_lost_connection_to_the_next_one() {
        let (hosts, bin) = (lost(), Path::new(THERE));
        let (_, round) = hosts.pause(bin).unwrap();
        hosts.reaching.join(bin, waits());
        assert_eq!(after(&hosts, Some(&NoWay::Missing)), (1, After::Nothing));
        assert!(hosts.is_due(bin, round), "still lost, and its pause goes on");
        hosts.reaching.join(bin, waits());
        assert!(!hosts.reaching.join(bin, None), "the pause ended meanwhile");
        assert_eq!(after(&hosts, Some(&NoWay::Missing)), (1, After::Pause));
        hosts.pause(bin).unwrap();
        assert!(!hosts.is_due(bin, round), "one pause at a time");
    }

    #[test]
    fn a_machine_that_never_answered_is_missing_and_one_of_another_version_is_not() {
        let (hosts, bin) = (Hosts::default(), Path::new(THERE));
        hosts.reaching.join(bin, waits());
        let other = NoWay::OtherVersion(Explained("update".into()));
        assert_eq!(after(&hosts, Some(&other)), (1, After::Nothing));
        assert!(hosts.hosts.borrow().is_empty());
        hosts.reaching.join(bin, waits());
        assert_eq!(after(&hosts, Some(&NoWay::Missing)), (1, After::Nothing));
        assert!(matches!(hosts.hosts.borrow().get(bin), Some(Machine::Missing(_))));
        hosts.reaching.join(bin, waits());
        assert_eq!(after(&hosts, None), (1, After::Nothing), "no session to join");
    }
}
