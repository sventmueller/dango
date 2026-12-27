use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_server_common::clients::Clients;
use ide_server_tabs::Tabs;
use ide_session::accounts::{Account, Chosen, Kind};
use ide_session::{Command, SessionState};
use ide_thread::Thread;
use ide_thread::actor::Actor;

use super::*;
use crate::agents::Agents;
use crate::testing::{end, limited_claude, login, start_launch, thread, until};

/// A server that keeps the accounts `first` and `second` in `accounts` and switches to the other at a limit.
struct Keeping {
    tabs: Tabs,
    connected: Clients,
    agents: Agents,
    accounts: PathBuf,
    active: Mutex<&'static str>,
    switches: bool,
}

impl Host for Keeping {
    fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    fn connected(&self) -> &Clients {
        &self.connected
    }

    fn agents(&self) -> &Agents {
        &self.agents
    }

    fn start_tab(&self, _: &str, _: &Actor) -> Result<Option<u64>, Explained> {
        Err(Explained("this server starts no tabs".into()))
    }

    fn prompt_goes(&self, _: &str, _: u64, _: &str, _: &Thread) {}

    fn prompt_waits(&self, _: &str, _: &Prompt) {}

    fn account(&self, harness: Harness) -> Option<Chosen> {
        let id = *self.active.lock_ignoring_poison();
        Some(Chosen {
            account: Account {
                id: id.into(),
                name: id.into(),
                kind: Kind::Login,
                harness,
            },
            accounts: self.accounts.clone(),
            key: None,
        })
    }

    fn limit_reached(&self, harness: Harness, id: &str, resets: Option<SystemTime>) -> Option<String> {
        assert_eq!((harness, id), (Harness::Claude, "first"));
        assert!(resets.is_some());
        self.switches.then(|| {
            *self.active.lock_ignoring_poison() = "second";
            "Second".to_owned()
        })
    }
}

fn run(name: &str, switches: bool) -> (Arc<Keeping>, u64, ide_core::testing::Scratch) {
    let dir = ide_core::testing::Scratch::new(name);
    let host = Arc::new_cyclic(|me: &Weak<Keeping>| Keeping {
        tabs: Tabs::default(),
        connected: Clients::default(),
        agents: Agents::new(me.clone()),
        accounts: dir.path().join("accounts"),
        active: Mutex::new("first"),
        switches,
    });
    (host.agents).assume_login_environment(login(&dir.path().join("config")));
    let mut launch = limited_claude(dir.path());
    launch.there = Some((dir.path().to_path_buf(), dir.path().to_path_buf()));
    launch.env.clear();
    let session = start_launch(&host.agents, &launch);
    crate::sessions::command(&host.agents, session, Command::Send(Prompt::new("work")));
    (host, session, dir)
}

/// The folder of the account and the command line of each start.
fn starts(dir: &ide_core::testing::Scratch) -> Vec<String> {
    let text = std::fs::read_to_string(dir.path().join("starts")).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

fn says(host: &Keeping, session: u64, text: &str) -> bool {
    let thread = thread(&host.agents, session);
    (thread.entries(&ide_thread::Lane::Main).iter()).any(|entry| match &entry.kind {
        ide_thread::EntryKind::AgentMessage(message) => &*message.markdown == text,
        _ => false,
    })
}

#[test]
fn a_session_of_this_machine_goes_on_with_the_next_account_at_its_limit() {
    let (host, session, dir) = run("server-account-switch", true);
    until(&host.agents, session, "the answer of the second account", || {
        says(&host, session, "done")
    });
    let starts = starts(&dir);
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert!(starts[0].starts_with("first ") && starts[1].starts_with("second "));
    assert!(
        crate::testing::warns(&host.agents, session, "Second"),
        "the thread says so"
    );
    end(&host.agents, session);
}

#[test]
fn a_session_stays_with_its_account_where_none_takes_over() {
    let (host, session, dir) = run("server-account-stays", false);
    until(&host.agents, session, "the end of the refused turn", || {
        let failed = |entry: &std::sync::Arc<ide_thread::Entry>| {
            let kind = &entry.kind;
            matches!(kind, ide_thread::EntryKind::Notice(ide_thread::Notice::Error { .. }))
        };
        (thread(&host.agents, session).entries(&ide_thread::Lane::Main).iter()).any(failed)
    });
    let state = crate::sessions::command(&host.agents, session, Command::State);
    assert!(
        matches!(state, Some(ide_session::Reply::State(SessionState { .. }))),
        "it runs on"
    );
    assert_eq!(starts(&dir).len(), 1);
    end(&host.agents, session);
}
