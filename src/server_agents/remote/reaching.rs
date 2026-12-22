//! Reaching a remote machine's server, one attempt per machine at a time whoever needs it: a start or a list that asks
//! while the connection is lost takes the place of the attempt after the pause, and the first one that connects joins
//! the machine's sessions again.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::explain::Explained;
use ide_remote::Forward;
use ide_server::Client;
use ide_server::net::Route;
use ide_session::SessionId;
use ide_ui_agent::Link;

use super::{Host, Hosts, Ids, bridge, direct};
use crate::context::AppContext;
use crate::leitstand::Back;

/// Why no connection to a machine's server came about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NoWay {
    /// It has none that answers.
    Missing,
    /// It is of another version and the words say which side has to be updated; a session may run in it.
    OtherVersion(Explained),
}

impl NoWay {
    fn link(self) -> Link {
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
enum After {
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
    pauses: Cell<u64>,
}

impl Reaching {
    /// Has `waits` hear of the attempt at `bin`, or with none that of the pause take part in it; whether it is to start
    /// now, as none is under way.
    fn join(&self, bin: &Path, waits: Option<Reached>) -> bool {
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
    fn over(&self, bin: &Path, failed: Option<&NoWay>) -> Option<(Vec<Reached>, After)> {
        let attempt = self.reaching.attempts.borrow_mut().remove(bin)?;
        let mut hosts = self.hosts.borrow_mut();
        let after = match (failed, hosts.get(bin)) {
            (None, Some(Host::Lost { .. } | Host::Connected { .. })) => After::Rejoin,
            (Some(_), Some(Host::Lost { .. })) if attempt.paused => After::Pause,
            (Some(NoWay::Missing), None | Some(Host::Missing(_))) => {
                hosts.insert(bin.to_path_buf(), Host::Missing(Instant::now()));
                After::Nothing
            }
            _ => After::Nothing,
        };
        Some((attempt.waiting, after))
    }

    /// The next pause of the lost connection to `bin` and its number.
    fn pause(&self, bin: &Path) -> Option<(Duration, u64)> {
        match self.hosts.borrow_mut().get_mut(bin)? {
            Host::Lost { backoff, pause, .. } => {
                let pauses = &self.reaching.pauses;
                pauses.set(pauses.get() + 1);
                *pause = pauses.get();
                Some((backoff.next(), *pause))
            }
            _ => None,
        }
    }

    /// Whether the connection to `bin` is still lost since the pause numbered `round` began.
    fn is_due(&self, bin: &Path, round: u64) -> bool {
        matches!(self.hosts.borrow().get(bin), Some(Host::Lost { pause, .. }) if *pause == round)
    }
}

/// Runs `then` with the connection to the server of the machine whose stand-ins are in `bin`, made off the main thread
/// where none is open.
pub(super) fn reach(back: &Back, bin: &Path, installed: bool, then: Reached) {
    let _ = back.with(|cx| {
        let hosts = &cx.server_agents().hosts;
        if let Some(known) = hosts.known(bin, installed) {
            return then(known.ok_or(NoWay::Missing));
        }
        let Some(forward) = Forward::of(bin) else {
            return then(Err(NoWay::Missing));
        };
        if hosts.reaching.join(bin, Some(then)) {
            begin(cx, bin, forward);
        }
    });
}

/// Reaches the machine `forward` leads to off the main thread for those who joined the attempt.
fn begin(cx: &AppContext, bin: &Path, forward: Forward) {
    let store = cx.secrets().connections();
    let (back, folder) = (cx.back(), bin.to_path_buf());
    let then = super::super::on_main(move |reached: Result<(Client, Route), NoWay>| {
        back.with(|cx| arrived(cx, &folder, reached));
    });
    let work = move || {
        let reached = ide_core::main_thread::guarded(Err(NoWay::Missing), || {
            let reached = direct::reach(&forward, Some(&store), &|| bridge(&forward));
            if let Ok((client, _)) = &reached {
                crate::ci_rules::tell(client);
            }
            reached
        });
        then(reached);
    };
    if let Err(error) = ide_ui_common::util::spawn("server-call", work) {
        ide_core::diag::report("remote server", format!("cannot connect: {}", error.0));
        arrived(cx, bin, Err(NoWay::Missing));
    }
}

/// Takes in what the attempt to reach the machine whose stand-ins are in `bin` found. After a connection that was lost
/// the sessions there are joined again, whoever asked for the new one.
fn arrived(cx: &AppContext, bin: &Path, reached: Result<(Client, Route), NoWay>) {
    let hosts = &cx.server_agents().hosts;
    let Some((waiting, after)) = hosts.over(bin, reached.as_ref().err()) else {
        return;
    };
    let reached = reached.map(|(client, route)| {
        let (client, ids) = hosts.install(&cx.back(), bin, client);
        if let (Route::Bridge, Some(forward)) = (route, Forward::of(bin)) {
            direct::pair_for_later(Arc::clone(&client), &forward, cx.secrets().connections());
        }
        (client, ids)
    });
    match (after, &reached) {
        (After::Rejoin, _) => {
            super::super::rejoin_all(cx, hosts.of(bin));
            super::super::asleep::connected(cx, Some(bin.to_path_buf()));
            crate::server_tabs::follow_there(cx, bin);
        }
        (After::Pause, Err(why)) => {
            relink(cx, bin, why.clone().link());
            later(cx, bin);
        }
        _ => {}
    }
    for then in waiting {
        then(reached.clone());
    }
}

/// The connection to the server of the machine whose stand-ins are in `bin` ended or stopped answering: its sessions'
/// tabs show that, and the app builds it again after a pause.
pub(super) fn dropped(cx: &AppContext, bin: &Path, client: &Arc<Client>) {
    let hosts = &cx.server_agents().hosts;
    {
        let mut all = hosts.hosts.borrow_mut();
        let Some(Host::Connected { client: known, .. }) = all.get(bin) else {
            return;
        };
        if !Arc::ptr_eq(known, client) {
            return;
        }
        let Some(Host::Connected {
            ids, since, backoff, ..
        }) = all.remove(bin)
        else {
            return;
        };
        let here: std::collections::HashSet<SessionId> = hosts.of(bin).into_iter().collect();
        let joining = super::super::joining(cx, |session| here.contains(&session));
        let backoff = backoff.after(since.elapsed(), joining);
        let lost = Host::Lost { ids, backoff, pause: 0 };
        all.insert(bin.to_path_buf(), lost);
    }
    cx.server_agents().asleep.forget(&Some(bin.to_path_buf()));
    ide_core::diag::report("remote server", format!("{}: the connection ended", bin.display()));
    relink(cx, bin, Link::Reconnecting);
    later(cx, bin);
}

/// Shows `link` in the tabs on the sessions of the machine whose stand-ins are in `bin`.
fn relink(cx: &AppContext, bin: &Path, link: Link) {
    let agents = cx.server_agents();
    for session in agents.hosts.of(bin) {
        let link = link.clone();
        agents.mirrors.with(session, move |mirror| {
            if mirror.link != Link::Missing {
                mirror.link = link;
            }
        });
        ide_ui_agent::session_link_changed(cx.agent(), session);
    }
}

/// Tries the lost connection to the machine whose stand-ins are in `bin` again after its next pause.
fn later(cx: &AppContext, bin: &Path) {
    let Some((pause, round)) = cx.server_agents().hosts.pause(bin) else {
        return;
    };
    let (back, bin) = (cx.back(), bin.to_path_buf());
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| attempt(cx, &bin, round));
    });
}

/// Whether tabs follow a session on the machine whose stand-ins are in `bin`, or rest on one asleep there, which would
/// miss what wakes it (R165).
fn is_needed(agents: &super::super::Agents, bin: &Path) -> bool {
    !agents.hosts.of(bin).is_empty() || agents.asleep.rests_in(&Some(bin.to_path_buf()), None)
}

/// Builds the lost connection to the machine whose stand-ins are in `bin` again after the pause numbered `round`,
/// directly or through the bridge as they answer now; a machine no tab needs any more is let go.
fn attempt(cx: &AppContext, bin: &Path, round: u64) {
    let agents = cx.server_agents();
    if !agents.hosts.is_due(bin, round) {
        return;
    }
    if !is_needed(agents, bin) {
        agents.hosts.hosts.borrow_mut().remove(bin);
        return;
    }
    let Some(forward) = Forward::of(bin) else {
        return relink(cx, bin, Link::Lost);
    };
    relink(cx, bin, Link::Reconnecting);
    if agents.hosts.reaching.join(bin, None) {
        begin(cx, bin, forward);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::super::health::Backoff;
    use super::super::super::{Agents, tests};
    use super::super::REMOTE_SESSIONS;
    use super::*;

    const THERE: &str = "/bin-there";

    /// The machines as the app knows them once the connection to one was lost.
    fn lost() -> Hosts {
        let hosts = Hosts::default();
        let lost = Host::Lost {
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
        let (_dir, _hub, client) = tests::served("reaching-joined");
        let connected = Host::Connected {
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
        assert!(matches!(hosts.hosts.borrow().get(bin), Some(Host::Missing(_))));
        hosts.reaching.join(bin, waits());
        assert_eq!(after(&hosts, None), (1, After::Nothing), "no session to join");
    }

    #[test]
    fn a_machine_is_needed_while_a_tab_follows_or_rests_on_a_session_there() {
        let agents = Agents::default();
        let (bin, session) = (Path::new("/bin-there"), SessionId::new(REMOTE_SESSIONS + 1));
        assert!(!is_needed(&agents, bin));
        (agents.hosts.sessions.borrow_mut()).insert(session, (bin.to_path_buf(), 3));
        assert!(is_needed(&agents, bin));
        agents.let_go(session);
        let sleeper = agents.asleep.rest_on(Some(bin.to_path_buf()), 3, "agent-1".into());
        assert!(is_needed(&agents, bin), "its last session fell asleep");
        assert!(!is_needed(&agents, Path::new("/elsewhere")));
        agents.asleep.end(&sleeper);
        assert!(!is_needed(&agents, bin), "the tab resting on it closed");
    }

    #[test]
    fn a_connection_that_ends_is_looked_for_while_a_tab_needs_the_machine_and_let_go_after() {
        let (_dir, _hub, client) = tests::served("reaching-dropped");
        let (cx, bin) = (AppContext::default(), Path::new(THERE));
        cx.leitstand_runtime().unbind();
        let hosts = || &cx.server_agents().hosts;
        super::super::connected_in_test(&cx, bin, Arc::clone(&client));
        assert!(super::super::host_client(&cx, bin).is_some_and(|open| Arc::ptr_eq(&open, &client)));
        let (_dir, _hub, another) = tests::served("reaching-another");
        dropped(&cx, bin, &another);
        assert!(
            super::super::host_client(&cx, bin).is_some(),
            "an older connection's end"
        );
        let session = SessionId::new(REMOTE_SESSIONS + 1);
        (hosts().sessions.borrow_mut()).insert(session, (bin.to_path_buf(), 3));
        dropped(&cx, bin, &client);
        assert!(super::super::host_client(&cx, bin).is_none());
        let round = hosts().reaching.pauses.get();
        assert!(hosts().is_due(bin, round), "the next attempt follows a pause");
        attempt(&cx, bin, round + 1);
        attempt(&cx, bin, round);
        assert!(
            hosts().is_due(bin, round),
            "without its stand-ins there is no way there"
        );
        hosts().forget(session);
        attempt(&cx, bin, round);
        assert!(hosts().hosts.borrow().is_empty(), "no tab needs it");
    }

    #[test]
    fn who_waited_for_the_connection_gets_it_and_one_that_failed_is_tried_again() {
        let (_dir, _hub, client) = tests::served("reaching-arrived");
        let client = Arc::try_unwrap(client).ok().expect("the only one");
        let (cx, bin) = (AppContext::default(), Path::new(THERE));
        cx.leitstand_runtime().unbind();
        let hosts = || &cx.server_agents().hosts;
        let heard = std::rc::Rc::new(RefCell::new(Vec::new()));
        let hears = || -> Option<Reached> {
            let heard = std::rc::Rc::clone(&heard);
            Some(Box::new(move |reached| {
                heard.borrow_mut().push(reached.map(|(client, _)| client.is_open()));
            }))
        };
        arrived(&cx, bin, Err(NoWay::Missing));
        hosts().hosts.borrow_mut().extend(lost().hosts.take());
        hosts().reaching.join(bin, hears());
        hosts().reaching.join(bin, None);
        arrived(&cx, bin, Err(NoWay::Missing));
        let round = hosts().reaching.pauses.get();
        assert!(hosts().is_due(bin, round));
        hosts().reaching.join(bin, hears());
        arrived(&cx, bin, Ok((client, Route::Bridge)));
        assert_eq!(*heard.borrow(), [Err(NoWay::Missing), Ok(true)]);
        assert!(super::super::host_client(&cx, bin).is_some());
        assert!(!hosts().is_due(bin, round), "found before the pause ended");
    }
}
