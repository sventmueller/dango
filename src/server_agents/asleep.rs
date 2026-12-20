//! The sessions a server released while idle, as tabs out of view show them (E453): a tab that comes back, or whose
//! connection came back, shows the conversation as the server tells it without waking the agent, and joins the session
//! under its number there once it comes to the front, gets a prompt, or once something else woke it, as the iPhone
//! that goes on with it (R165).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ide_session::{Command, Reply, SessionId};
use ide_thread::Thread;
use ide_ui_agent::{Rested, Sleeper, Unreached};
use ide_wire::SessionEntry;

use super::calls::READ;
use super::health::Backoff;
use super::way::Way;
use super::{Agents, on_main, remote};
use crate::context::AppContext;

/// The server a session sleeps in: the app's own, or a remote machine's by its workspace's stand-ins folder.
pub(super) type Server = Option<PathBuf>;

#[derive(Default)]
pub(super) struct Asleep {
    /// The sessions asleep in each server as it listed them last, by the agent's id.
    listed: RefCell<HashMap<Server, HashMap<String, u64>>>,
    /// The sessions tabs rest on, with their number there.
    resting: RefCell<HashMap<Sleeper, u64>>,
    /// The servers being looked at, each with whether another look is due after it.
    looking: RefCell<HashMap<Server, bool>>,
    /// The pauses before a server whose last looks did not bring everything is looked at again, with how many looks
    /// began there, so a pause another look overtook ends in nothing.
    pauses: RefCell<HashMap<Server, (Backoff, u64)>>,
}

/// What a look at a server found: its sessions, and the conversation of each that sleeps with tabs resting on it.
pub(super) struct Look {
    pub(super) entries: Vec<SessionEntry>,
    pub(super) threads: Vec<(String, Arc<Thread>)>,
    /// Whether the server did not tell every conversation now, such as one it had no room for (E473).
    pub(super) missed: bool,
}

impl Asleep {
    /// Takes in which of `entries`, the sessions of `server`, sleep.
    pub(super) fn listed(&self, server: &Server, entries: &[SessionEntry]) {
        let asleep = (entries.iter().filter(|entry| entry.parked))
            .filter_map(|entry| Some((entry.resume.clone()?, entry.id)))
            .collect();
        self.listed.borrow_mut().insert(server.clone(), asleep);
    }

    /// Forgets what `server` listed, as its connection is new or gone.
    pub(super) fn forget(&self, server: &Server) {
        self.listed.borrow_mut().remove(server);
    }

    /// Whether `server` listed its session `there` as asleep.
    pub(super) fn sleeps(&self, server: &Server, there: u64) -> bool {
        (self.listed.borrow().get(server)).is_some_and(|asleep| asleep.values().any(|id| *id == there))
    }

    /// Has tabs rest on the session `resume` where `server` listed it as asleep.
    pub(super) fn rest(&self, server: Server, resume: &str) -> Option<Sleeper> {
        let there = *self.listed.borrow().get(&server)?.get(resume)?;
        Some(self.rest_on(server, there, resume.to_owned()))
    }

    /// Has tabs rest on the session `resume`, which sleeps in `server` as `there`.
    pub(super) fn rest_on(&self, server: Server, there: u64, resume: String) -> Sleeper {
        let sleeper = Sleeper { server, resume };
        self.resting.borrow_mut().insert(sleeper.clone(), there);
        sleeper
    }

    pub(super) fn rests(&self, sleeper: &Sleeper) -> bool {
        self.resting.borrow().contains_key(sleeper)
    }

    /// Whether tabs rest on a session of `server`, the one numbered `there` where it is given.
    pub(super) fn rests_in(&self, server: &Server, there: Option<u64>) -> bool {
        (self.resting.borrow().iter())
            .any(|(sleeper, id)| sleeper.server == *server && there.is_none_or(|there| there == *id))
    }

    /// The agent's ids of the sessions of `server` that tabs rest on.
    pub(super) fn of(&self, server: &Server) -> HashSet<String> {
        (self.resting.borrow().iter())
            .filter(|(sleeper, _)| sleeper.server == *server)
            .map(|(sleeper, _)| sleeper.resume.clone())
            .collect()
    }

    /// Lets the session `sleeper` go, as the tab resting on it closes; its number there.
    pub(super) fn end(&self, sleeper: &Sleeper) -> Option<u64> {
        self.resting.borrow_mut().remove(sleeper)
    }

    /// Takes in `entries`, the sessions of `server`: the sessions tabs rested on that woke or are gone, which they
    /// rest on no longer.
    pub(super) fn took(&self, server: &Server, entries: &[SessionEntry]) -> Vec<(Sleeper, Rested)> {
        self.listed(server, entries);
        let mut over = Vec::new();
        self.resting.borrow_mut().retain(|sleeper, there| {
            if sleeper.server != *server {
                return true;
            }
            let entry = entries
                .iter()
                .find(|entry| entry.resume.as_deref() == Some(&sleeper.resume));
            let now = match entry {
                Some(entry) if entry.parked => {
                    *there = entry.id;
                    return true;
                }
                Some(_) => Rested::Woke,
                None => Rested::Gone,
            };
            over.push((sleeper.clone(), now));
            false
        });
        over
    }

    /// Whether a look at `server` is to start now; one under way only notes that another is due after it.
    pub(super) fn begin(&self, server: &Server) -> bool {
        let mut looking = self.looking.borrow_mut();
        if let Some(due) = looking.get_mut(server) {
            *due = true;
            return false;
        }
        looking.insert(server.clone(), false);
        self.pauses.borrow_mut().entry(server.clone()).or_default().1 += 1;
        true
    }

    /// The look at `server` brought everything, or `missed` some: then the pause before the next one, with the look it
    /// follows.
    fn went(&self, server: &Server, missed: bool) -> Option<(Duration, u64)> {
        let mut pauses = self.pauses.borrow_mut();
        let (backoff, looks) = pauses.entry(server.clone()).or_default();
        if !missed {
            *backoff = Backoff::default();
            return None;
        }
        Some((backoff.next(), *looks))
    }

    /// Whether no other look at `server` began since the one numbered `look`.
    fn is_due(&self, server: &Server, look: u64) -> bool {
        self.pauses
            .borrow()
            .get(server)
            .is_some_and(|(_, looks)| *looks == look)
    }

    /// The look at `server` is over; whether another is due.
    pub(super) fn over(&self, server: &Server) -> bool {
        self.looking.borrow_mut().remove(server).unwrap_or(false)
    }
}

/// The sessions `way` reaches and the conversations of those in `resting` that sleep, the list read first, so a session
/// woken after it tells of news the app hears; `None` where the list did not come. Wakes no session.
pub(super) fn ask(way: &dyn Way, resting: &HashSet<String>) -> Option<Look> {
    let entries = way.sessions(READ)?;
    let asleep = |entry: &&SessionEntry| entry.parked && entry.resume.as_ref().is_some_and(|id| resting.contains(id));
    let mut missed = false;
    let threads = (entries.iter().filter(asleep))
        .filter_map(|entry| {
            let _turn = way.turn(&ide_server::Front::default());
            match way.plain(entry.id, &Command::Thread, READ) {
                Ok(Reply::Thread(thread)) => Some((entry.resume.clone()?, Arc::new(*thread))),
                answer => {
                    missed |= matches!(answer, Err(Unreached::Unreachable | Unreached::Unanswered));
                    None
                }
            }
        })
        .collect();
    Some(Look {
        entries,
        threads,
        missed,
    })
}

/// Has tabs rest on the session `resume` where the server for `folder` keeps it asleep, and reads its conversation for
/// them.
pub(super) fn rest(cx: &AppContext, folder: &Path, resume: &str) -> Option<Sleeper> {
    let server = ide_remote::registry::bin_for(folder);
    let sleeper = cx.server_agents().asleep.rest(server.clone(), resume)?;
    look(cx, server);
    Some(sleeper)
}

/// The app's `session` sleeps in its server as `there`: its tabs, which do not need it now, rest on it instead of
/// following it.
pub(super) fn fell_asleep(cx: &AppContext, session: SessionId, there: u64, resume: String) {
    let agents = cx.server_agents();
    let server = agents.hosts.bin(session);
    agents.let_go(session);
    let sleeper = agents.asleep.rest_on(server.clone(), there, resume);
    ide_ui_agent::session_rests(cx.agent(), session, &sleeper);
    look(cx, server);
}

/// The session `there` of `server` has news: one that tabs rest on may have been woken, which the server's list tells
/// (R165).
pub(super) fn fed(cx: &AppContext, server: &Server, there: u64) {
    if cx.server_agents().asleep.rests_in(server, Some(there)) {
        look(cx, server.clone());
    }
}

/// The app reached `server` again: what happened meanwhile to the sessions tabs rest on is read again.
pub(super) fn connected(cx: &AppContext, server: Server) {
    cx.server_agents().asleep.forget(&server);
    if cx.server_agents().asleep.rests_in(&server, None) {
        look(cx, server);
    }
}

/// The open connection to `server`.
pub(super) fn client(cx: &AppContext, server: &Server) -> Option<Arc<ide_server::Client>> {
    match server {
        None => cx.server().client(),
        Some(bin) => remote::host_client(cx, bin),
    }
}

/// Reads off the main thread what became of the sessions of `server` tabs rest on and tells the tabs.
fn look(cx: &AppContext, server: Server) {
    let asleep = &cx.server_agents().asleep;
    let Some(client) = client(cx, &server) else {
        return;
    };
    if !asleep.begin(&server) {
        return;
    }
    let (back, resting) = (cx.back(), asleep.of(&server));
    let then = on_main(move |found: Option<Look>| {
        back.with(|cx| looked(cx, server, found));
    });
    crate::server_link::off_main(move || then(ask(&*client, &resting)));
}

fn looked(cx: &AppContext, server: Server, found: Option<Look>) {
    let asleep = &cx.server_agents().asleep;
    let again = asleep.went(&server, found.as_ref().is_none_or(|found| found.missed));
    if let Some(found) = found {
        for (sleeper, now) in asleep.took(&server, &found.entries) {
            ide_ui_agent::session_rested(cx.agent(), &sleeper, &now);
        }
        for (resume, thread) in found.threads {
            let sleeper = Sleeper {
                server: server.clone(),
                resume,
            };
            if asleep.rests(&sleeper) {
                ide_ui_agent::session_rested(cx.agent(), &sleeper, &Rested::Sleeps(thread));
            }
        }
    }
    if asleep.over(&server) {
        return look(cx, server);
    }
    let Some((pause, look)) = again else { return };
    let back = cx.back();
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| {
            let asleep = &cx.server_agents().asleep;
            if asleep.is_due(&server, look) && asleep.rests_in(&server, None) {
                self::look(cx, server);
            }
        });
    });
}

impl Agents {
    /// Lets `session` go here while it stays as it is in its server, so a start joins it there again.
    pub(super) fn let_go(&self, session: SessionId) {
        self.mirrors.remove(session);
        self.hosts.forget(session);
        self.moved.borrow_mut().remove(&session);
        self.known.borrow_mut().remove(&session);
        self.lanes.close(session);
    }
}

/// The session `resume` of `way` where it sleeps there, told without waking it.
pub(super) fn found(way: &dyn Way, resume: &str) -> Result<Option<u64>, Unreached> {
    let entries = way.sessions(READ).ok_or(Unreached::Unanswered)?;
    Ok((entries.iter())
        .find(|entry| entry.parked && entry.resume.as_deref() == Some(resume))
        .map(|entry| entry.id))
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::rest_on_the_only_session;

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, resume: &str, parked: bool) -> SessionEntry {
        SessionEntry {
            id,
            resume: Some(resume.into()),
            title: None,
            parked,
        }
    }

    fn sleeper(server: &Server, resume: &str) -> Sleeper {
        Sleeper {
            server: server.clone(),
            resume: resume.into(),
        }
    }

    #[test]
    fn sessions_two_servers_know_under_one_id_are_rested_on_and_end_apart() {
        let asleep = Asleep::default();
        let (here, there): (Server, Server) = (None, Some("/bin-there".into()));
        asleep.listed(&here, &[entry(40, "copied", true)]);
        asleep.listed(&there, &[entry(7, "copied", true)]);
        let own = asleep.rest(here.clone(), "copied").unwrap();
        let other = asleep.rest(there.clone(), "copied").unwrap();
        assert_ne!(own, other);
        assert!(asleep.rests_in(&here, Some(40)) && asleep.rests_in(&there, Some(7)));
        let over = asleep.took(&there, &[entry(7, "copied", false)]);
        assert!(matches!(&over[..], [(woke, Rested::Woke)] if *woke == other));
        assert_eq!(asleep.end(&other), None);
        assert_eq!(asleep.end(&own), Some(40), "the other server's news left it");
    }

    #[test]
    fn only_a_session_its_server_lists_as_asleep_is_rested_on() {
        let asleep = Asleep::default();
        assert_eq!(asleep.rest(None, "a"), None, "nothing listed, as before the first read");
        let there: Server = Some("/bin-there".into());
        asleep.listed(&None, &[entry(40, "a", true), entry(41, "b", false)]);
        asleep.listed(&there, &[entry(40, "c", true)]);
        assert!(asleep.sleeps(&None, 40) && !asleep.sleeps(&None, 41) && !asleep.sleeps(&there, 41));
        assert_eq!(asleep.rest(None, "a"), Some(sleeper(&None, "a")));
        assert_eq!(asleep.rest(None, "b"), None, "it runs");
        assert_eq!(asleep.rest(None, "c"), None, "another server has it");
        assert_eq!(asleep.rest(there.clone(), "c"), Some(sleeper(&there, "c")));
        assert!(asleep.rests_in(&there, Some(40)) && !asleep.rests_in(&there, Some(41)));
        asleep.forget(&there);
        assert!(!asleep.sleeps(&there, 40));
        assert!(
            asleep.rests(&sleeper(&there, "c")),
            "a lost connection leaves the tab resting"
        );
    }

    #[test]
    fn a_session_that_woke_or_is_gone_is_rested_on_no_longer_and_the_rest_stays() {
        let asleep = Asleep::default();
        asleep.listed(
            &None,
            &[entry(1, "wakes", true), entry(2, "goes", true), entry(3, "stays", true)],
        );
        for resume in ["wakes", "goes", "stays"] {
            asleep.rest(None, resume);
        }
        let elsewhere = asleep.rest_on(Some("/bin-there".into()), 1, "elsewhere".into());
        let mut over = asleep.took(&None, &[entry(1, "wakes", false), entry(9, "stays", true)]);
        over.sort_by(|a, b| a.0.resume.cmp(&b.0.resume));
        assert!(
            matches!(&over[..], [(goes, Rested::Gone), (wakes, Rested::Woke)] if goes.resume == "goes" && wakes.resume == "wakes")
        );
        assert!(asleep.rests_in(&None, Some(9)), "under its number there now");
        assert!(asleep.rests(&elsewhere), "another server's list says nothing of it");
        assert_eq!(asleep.end(&sleeper(&None, "stays")), Some(9));
        assert!(asleep.took(&None, &[]).is_empty(), "a closed tab rests on nothing");
    }

    #[test]
    fn news_while_a_look_runs_ask_for_one_more_after_it() {
        let asleep = Asleep::default();
        assert!(asleep.begin(&None));
        assert!(asleep.begin(&Some("/bin-there".into())), "each server on its own");
        assert!(!asleep.begin(&None) && !asleep.begin(&None));
        assert!(asleep.over(&None), "one more for both");
        assert!(asleep.begin(&None));
        assert!(!asleep.over(&None));
    }

    #[test]
    fn a_look_that_missed_something_goes_again_further_apart_until_one_brought_everything_or_another_began() {
        let asleep = Asleep::default();
        let mut pauses = Vec::new();
        for _ in 0..3 {
            assert!(asleep.begin(&None));
            let (pause, look) = asleep.went(&None, true).expect("another look");
            assert!(asleep.is_due(&None, look));
            assert!(!asleep.over(&None));
            pauses.push(pause.as_secs());
        }
        assert_eq!(pauses, [1, 2, 4]);
        asleep.begin(&None);
        assert_eq!(asleep.went(&None, false), None);
        asleep.over(&None);
        asleep.begin(&None);
        let (pause, look) = asleep.went(&None, true).expect("another look");
        assert_eq!(pause.as_secs(), 1, "from the shortest after it worked");
        asleep.over(&None);
        asleep.begin(&None);
        assert!(!asleep.is_due(&None, look), "another look overtook it");
    }
}
