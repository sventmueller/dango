//! Reaching a remote machine's server, one attempt per machine at a time whoever needs it: a start or a list that asks
//! while the connection is lost takes the place of the attempt after the pause, and the first one that connects joins
//! the machine's sessions again.

use std::path::Path;
use std::sync::Arc;

use ide_agent_host::reach::Link;
use ide_remote::Forward;
use ide_server_client::Client;
use ide_server_net::Route;
use ide_session::SessionId;

use super::{bridge, direct};
use crate::following::rejoin_all;
use crate::hop::{on_main, spawn};
use crate::hosts::{After, Machine, NoWay, Reached};
use crate::{Agents, Back, Host, links, resting};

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
fn begin(cx: &dyn Host, bin: &Path, forward: Forward) {
    let store = cx.connections();
    let greet = cx.greeting();
    let (back, folder) = (cx.back(), bin.to_path_buf());
    let then = on_main(move |reached: Result<(Client, Route), NoWay>| {
        back.with(|cx| arrived(cx, &folder, reached));
    });
    let work = move || {
        let reached = ide_core::main_thread::guarded(Err(NoWay::Missing), || {
            let reached = direct::reach(&forward, Some(&store), &|| bridge(&forward));
            if let Ok((client, _)) = &reached {
                greet(client);
            }
            reached
        });
        then(reached);
    };
    if let Err(error) = spawn("server-call", work) {
        ide_core::diag::report("remote server", format!("cannot connect: {error}"));
        arrived(cx, bin, Err(NoWay::Missing));
    }
}

/// Takes in what the attempt to reach the machine whose stand-ins are in `bin` found. After a connection that was lost
/// the sessions there are joined again, whoever asked for the new one.
fn arrived(cx: &dyn Host, bin: &Path, reached: Result<(Client, Route), NoWay>) {
    let hosts = &cx.server_agents().hosts;
    let Some((waiting, after)) = hosts.over(bin, reached.as_ref().err()) else {
        return;
    };
    let reached = reached.map(|(client, route)| {
        let (client, ids) = hosts.install(&cx.back(), bin, client);
        if let (Route::Bridge, Some(forward)) = (route, Forward::of(bin)) {
            direct::pair_for_later(Arc::clone(&client), &forward, cx.connections());
        }
        (client, ids)
    });
    match (after, &reached) {
        (After::Rejoin, _) => {
            rejoin_all(cx, hosts.of(bin));
            resting::connected(cx, Some(bin.to_path_buf()));
        }
        (After::Pause, Err(why)) => {
            relink(cx, bin, why.clone().link());
            later(cx, bin);
        }
        _ => {}
    }
    if reached.is_ok() {
        cx.follow_there(bin);
    }
    for then in waiting {
        then(reached.clone());
    }
}

/// The connection to the server of the machine whose stand-ins are in `bin` ended or stopped answering: its sessions'
/// tabs show that, and the app builds it again after a pause.
pub(super) fn dropped(cx: &dyn Host, bin: &Path, client: &Arc<Client>) {
    let hosts = &cx.server_agents().hosts;
    {
        let mut all = hosts.hosts.borrow_mut();
        let Some(Machine::Connected { client: known, .. }) = all.get(bin) else {
            return;
        };
        if !Arc::ptr_eq(known, client) {
            return;
        }
        let Some(Machine::Connected {
            ids, since, backoff, ..
        }) = all.remove(bin)
        else {
            return;
        };
        let here: std::collections::HashSet<SessionId> = hosts.of(bin).into_iter().collect();
        let joining = links::joining(cx, |session| here.contains(&session));
        let backoff = backoff.after(since.elapsed(), joining);
        let lost = Machine::Lost { ids, backoff, pause: 0 };
        all.insert(bin.to_path_buf(), lost);
    }
    cx.server_agents().asleep.forget(&Some(bin.to_path_buf()));
    ide_core::diag::report("remote server", format!("{}: the connection ended", bin.display()));
    relink(cx, bin, Link::Reconnecting);
    later(cx, bin);
}

/// Shows `link` in the tabs on the sessions of the machine whose stand-ins are in `bin`.
fn relink(cx: &dyn Host, bin: &Path, link: Link) {
    let agents = cx.server_agents();
    for session in agents.hosts.of(bin) {
        let link = link.clone();
        agents.mirrors.with(session, move |mirror| {
            if mirror.link != Link::Missing {
                mirror.link = link;
            }
        });
        cx.session_link_changed(session);
    }
}

/// Tries the lost connection to the machine whose stand-ins are in `bin` again after its next pause.
fn later(cx: &dyn Host, bin: &Path) {
    let Some((pause, round)) = cx.server_agents().hosts.pause(bin) else {
        return;
    };
    let (back, bin) = (cx.back(), bin.to_path_buf());
    ide_core::main_thread::main_after(pause, move || {
        back.with(|cx| attempt(cx, &bin, round));
    });
}

/// Whether tabs follow a session on the machine whose stand-ins are in `bin`, or rest on one asleep there, which would
/// miss what wakes it.
fn is_needed(agents: &Agents, bin: &Path) -> bool {
    !agents.hosts.of(bin).is_empty() || agents.asleep.rests_in(&Some(bin.to_path_buf()), None)
}

/// Builds the lost connection to the machine whose stand-ins are in `bin` again after the pause numbered `round`,
/// directly or through the bridge as they answer now; a machine no tab needs and no window follows is let go.
fn attempt(cx: &dyn Host, bin: &Path, round: u64) {
    let agents = cx.server_agents();
    if !agents.hosts.is_due(bin, round) {
        return;
    }
    if !is_needed(agents, bin) && !cx.follows_there(bin) {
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
    use std::cell::RefCell;

    use super::*;
    use crate::hosts::REMOTE_SESSIONS;
    use crate::hosts::tests::{THERE, lost};
    use crate::testing::{TestHost, served};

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
        let (_dir, _hub, client) = served("reaching-dropped");
        let (cx, bin) = (TestHost::default(), Path::new(THERE));
        let hosts = || &cx.server_agents().hosts;
        super::super::connected_in_test(&cx, bin, Arc::clone(&client));
        assert!(super::super::host_client(&cx, bin).is_some_and(|open| Arc::ptr_eq(&open, &client)));
        let (_dir, _hub, another) = served("reaching-another");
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
    fn a_connection_that_ends_is_looked_for_while_a_window_follows_the_tabs_there() {
        let (_dir, _hub, client) = served("reaching-followed");
        let (cx, bin) = (TestHost::default(), Path::new(THERE));
        let hosts = || &cx.server_agents().hosts;
        cx.follows.set(true);
        super::super::connected_in_test(&cx, bin, Arc::clone(&client));
        dropped(&cx, bin, &client);
        let round = hosts().reaching.pauses.get();
        attempt(&cx, bin, round);
        assert!(hosts().is_due(bin, round), "the machine is still looked for");
        cx.follows.set(false);
        attempt(&cx, bin, round);
        assert!(hosts().hosts.borrow().is_empty(), "nothing needs it any more");
    }

    #[test]
    fn the_tabs_of_a_machine_reached_for_the_first_time_are_read() {
        let (_dir, _hub, client) = served("reaching-first");
        let client = Arc::try_unwrap(client).ok().expect("the only one");
        let (cx, bin) = (TestHost::default(), Path::new(THERE));
        cx.server_agents().hosts.reaching.join(bin, None);
        arrived(&cx, bin, Ok((client, Route::Bridge)));
        assert_eq!(cx.take_told(), [format!("follow {THERE}")]);
    }

    #[test]
    fn who_waited_for_the_connection_gets_it_and_one_that_failed_is_tried_again() {
        let (_dir, _hub, client) = served("reaching-arrived");
        let client = Arc::try_unwrap(client).ok().expect("the only one");
        let (cx, bin) = (TestHost::default(), Path::new(THERE));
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
