//! Tabs out of view on sessions the server released while idle (E453): nothing the Mac does for them wakes the
//! session, and they join it under its number there once it is needed or something else woke it (R165). The server
//! releases a session after minutes, so the network says it did ([`super::net::Net::sleep`]).

use ide_session::{Command, Prompt};
use ide_wire::TabEntry;

use super::super::{asleep, mirror};
use super::*;

impl World {
    /// Whether the session of the server's tab `entry` sleeps there.
    pub(super) fn sleeps(&self, entry: &TabEntry) -> bool {
        (entry.session).is_some_and(|there| self.mac.agents.asleep.sleeps(&None, there))
    }

    /// Whether no tab needs `session` now, as `following::may_rest` asks.
    pub(super) fn may_rest(&self, session: SessionId) -> bool {
        let unclear = (self.mac.agents.mirrors).with(session, |mirror: &mut mirror::Mirror| mirror.holds_unclear());
        unclear == Some(false) && !self.tabs_on(session).iter().any(|tab| tab.needs_session())
    }

    /// The tabs on `session` rest on it from now on, as `resting::fell_asleep` has it.
    pub(super) fn fell_asleep(&mut self, session: SessionId, there: u64, resume: String) {
        let tabs = self.tabs_on(session);
        self.mac.agents.let_go(session);
        let sleeper = self.mac.agents.asleep.rest_on(None, there, resume);
        for tab in tabs {
            tab.session_rests(&sleeper);
        }
        self.look();
    }

    /// The server's session `there` has news, as `resting::fed` takes it.
    pub(super) fn fed(&mut self, there: u64) {
        if self.mac.agents.asleep.rests_in(&None, Some(there)) {
            self.look();
        }
    }

    /// Reads what became of the sessions tabs rest on and tells the tabs, as `resting::look` does.
    pub(super) fn look(&mut self) {
        let agents = Rc::clone(&self.mac.agents);
        if !agents.asleep.rests_in(&None, None) {
            return;
        }
        let Some(found) = asleep::ask(&*self.net, &agents.asleep.of(&None)) else {
            return;
        };
        let sleeping = (found.threads.into_iter()).map(|(resume, thread)| {
            let sleeper = ide_agent_host::reach::Sleeper { server: None, resume };
            (sleeper, ide_agent_host::reach::Rested::Sleeps(thread))
        });
        for (sleeper, now) in (agents.asleep.took(&None, &found.entries).into_iter()).chain(sleeping) {
            for tab in self.agent_tabs() {
                tab.session_rested(&sleeper, &now);
            }
        }
        self.pump.drain();
    }

    /// The first tab's session as the server numbers it, once a prompt ran in it and the agent named it.
    fn talked(&mut self, text: &str) -> u64 {
        self.send(text);
        self.settle("the agent to name its conversation", |world| {
            world.tab().thread().session().is_some()
        });
        self.settle_all();
        self.there(&self.tab()).expect("a session")
    }

    /// The connection breaks, the server releases its session `there`, and the Mac is back.
    fn away_while_it_fell_asleep(&mut self, there: u64) {
        self.cut();
        self.net.sleep(there);
        self.reconnect();
    }

    /// Whether `tab` shows the prompt `text`.
    fn shows(tab: &Headless, text: &str) -> bool {
        format!("{:?}", entries(&tab.thread())).contains(text)
    }
}

/// A world whose tab runs as the server's tab of a workspace, or in a session of its own.
fn world(name: &str, kept: bool) -> World {
    let mut world = World::bare(name);
    if kept {
        let folder = world.agent.folder();
        world.workspace(&folder, true);
    }
    world.open_tab(None);
    world
}

#[test]
fn a_tab_out_of_view_leaves_its_session_asleep_over_a_reconnect_and_joins_it_in_front() {
    for (name, kept) in [("rest-kept", true), ("rest-own", false)] {
        let mut world = world(name, kept);
        let there = world.talked("before the break");
        world.away_while_it_fell_asleep(there);
        let tab = world.tab();
        assert!(tab.rests() && !tab.is_live(), "{name}: it rests");
        assert!(
            World::shows(&tab, "before the break"),
            "{name}: and shows the conversation"
        );
        assert_eq!(world.net.woken(), 0, "{name}: nothing woke the session");
        let starts = world.agent.starts().len();
        tab.bring_to_front();
        world.pump.drain();
        assert!(tab.is_live() && !tab.rests(), "{name}");
        assert_eq!(world.there(&tab), Some(there), "{name}: the same session of the server");
        world.send("in front again");
        world.settle_all();
        world.verdict(&["before the break", "in front again"]);
        assert_eq!(world.agent.starts().len(), starts, "{name}: no second agent");
    }
}

#[test]
fn a_tab_in_front_or_with_a_prompt_waiting_joins_its_session_though_it_slept() {
    let mut world = world("rest-needed", true);
    let there = world.talked("first");
    world.cut();
    world.send("typed while away");
    world.net.sleep(there);
    world.reconnect();
    assert_eq!(world.there(&world.tab()), Some(there), "the prompt needs it");
    world.settle_all();
    world.verdict(&["first", "typed while away"]);
    world.tab().bring_to_front();
    world.away_while_it_fell_asleep(there);
    assert_eq!(world.there(&world.tab()), Some(there), "the user looks at it");
    assert_eq!(world.net.woken(), 2);
}

#[test]
fn a_prompt_in_a_resting_tab_goes_out_once_in_the_same_session() {
    let mut world = world("rest-prompt", true);
    let there = world.talked("first");
    world.away_while_it_fell_asleep(there);
    world.send("wakes it");
    assert_eq!(world.there(&world.tab()), Some(there));
    world.settle("the prompt to reach the agent", |world| {
        world.agent.prompted("wakes it") == 1
    });
    world.settle_all();
    world.verdict(&["first", "wakes it"]);
}

#[test]
fn a_resting_tab_follows_its_session_again_once_the_iphone_goes_on_with_it() {
    let mut world = world("rest-iphone", true);
    let there = world.talked("first");
    world.away_while_it_fell_asleep(there);
    assert!(world.tab().rests());
    assert!(world.net.wake(there), "the iPhone's prompt wakes it");
    let prompt = Prompt {
        message: message("from the iPhone", Vec::new()),
        ..Prompt::default()
    };
    let sent = Way::once(&world.server().direct, there, "iphone-1", &Command::Send(prompt), WAIT);
    assert!(
        matches!(sent, Some(ide_server_client::SessionOutcome::Answered(_))),
        "{sent:?}"
    );
    world.settle("the tab to show what the iPhone sent", |world| {
        let tab = world.tab();
        tab.is_live() && World::shows(&tab, "from the iPhone")
    });
    assert_eq!(world.there(&world.tab()), Some(there));
    assert!(!world.mac.agents.asleep.rests_in(&None, None));
}

#[test]
fn a_tab_the_servers_list_opens_shows_a_sleeping_session_without_waking_it() {
    let mut world = world("rest-list", true);
    let there = world.talked("said before the launch");
    let session = world.tab().session().expect("a session");
    world.mac.windows.clear();
    world.mac.tabs.kept_mut().bound.clear();
    world.mac.agents.let_go(session);
    world.net.sleep(there);
    world.follow();
    let tab = world.tab();
    assert!(tab.rests() && tab.shown().starts == 0);
    assert!(World::shows(&tab, "said before the launch"), "read while it sleeps");
    assert_eq!(world.net.woken(), 0);
    tab.bring_to_front();
    world.pump.drain();
    assert_eq!(world.there(&tab), Some(there));
}

#[test]
fn a_resting_tab_that_closes_ends_its_session_and_one_gone_meanwhile_starts_afresh() {
    let mut world = world("rest-close", false);
    let there = world.talked("first");
    world.away_while_it_fell_asleep(there);
    let local = world.mac.windows[0].local.clone();
    world.close_tab(&local);
    let left = world.server().direct.session_list(WAIT).expect("a list").sessions;
    assert!(left.iter().all(|entry| entry.id != there), "{left:?}");
    let tab = world.open_tab(None);
    let there = world.talked("second");
    world.away_while_it_fell_asleep(there);
    world.net.end(there, WAIT);
    world.look();
    assert!(
        !tab.rests() && tab.waits(),
        "it waits to start as any tab without a session"
    );
    tab.bring_to_front();
    world.pump.drain();
    assert!(tab.is_live());
}
