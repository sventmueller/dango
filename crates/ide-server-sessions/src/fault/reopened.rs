//! A past conversation opened again and again under the thread it always had, its tab closed in between.

use std::collections::HashSet;

use super::super::calls::{Start, tests::through};
use super::super::tabbed;
use super::*;
use crate::tabs::TabStart;
use crate::tabs::plan::agent_key;

const CONVERSATION: &str = "5f0c2a56-3c1e-4f7e-9d53-0a4f2f1f7c11";

#[test]
fn a_past_session_opened_again_after_its_tab_closed_runs_in_its_new_tab_under_its_title() {
    let mut world = World::bare("reopened");
    let folder = world.agent.folder();
    let workspace = world.workspace(&folder, true);
    let client = world.net.client().expect("a connection");
    let mut before = HashSet::new();
    for round in 0..3 {
        let mut launch = world.agent.launch_in(&folder);
        launch.resume = Some(CONVERSATION.into());
        let tab = TabStart::Open {
            workspace: workspace.clone(),
            agent: ide_session::agents::CLAUDE,
            title: Some("Fix the build".into()),
        };
        let keys = (agent_key("thread-1"), format!("feed-{round}"));
        let (tell, heard) = mpsc::channel();
        let step = tabbed::start(Arc::clone(&client), launch, tab, &before, keys, move |found| {
            let _ = tell.send(found);
        });
        through(step);
        let ((start, opened), entry) = heard.try_recv().expect("the start settles");
        let entry = entry.expect("the server answers with the tab");
        let Start::There(there) = start else {
            panic!("round {round}: the session did not start");
        };
        assert!(
            matches!(opened, Some(Ok(_))),
            "round {round}: the tab reaches its session"
        );
        assert!(before.insert(there), "round {round}: a session of its own");
        let lists = client.tabs(Some(&workspace), WAIT).expect("the server lists the tabs");
        let listed: Vec<_> = (lists[0].tabs.iter())
            .map(|tab| (&tab.id, tab.title.as_str(), tab.conversation.as_deref()))
            .collect();
        assert_eq!(listed, [(&entry.id, "Fix the build", Some(CONVERSATION))]);
        client.close_tab(&entry.id, WAIT).expect("the tab closes");
    }
}

#[test]
fn a_running_conversation_whose_tab_the_server_refuses_is_joined_instead_of_started_again() {
    let mut world = World::bare("resumed-refused");
    let folder = world.agent.folder();
    let workspace = world.workspace(&folder, true);
    let client = world.net.client().expect("a connection");
    let start = |workspace: &str, key: &str| {
        let mut launch = world.agent.launch_in(&folder);
        launch.resume = Some(CONVERSATION.into());
        let tab = TabStart::Open {
            workspace: workspace.into(),
            agent: ide_session::agents::CLAUDE,
            title: None,
        };
        let keys = (agent_key(key), format!("feed-{key}"));
        let (tell, heard) = mpsc::channel();
        through(tabbed::start(
            Arc::clone(&client),
            launch,
            tab,
            &HashSet::new(),
            keys,
            move |found| {
                let _ = tell.send(found);
            },
        ));
        heard.try_recv().expect("the start settles")
    };
    let ((Start::There(running), _), Some(_)) = start(&workspace, "thread-1") else {
        panic!("the conversation starts as a tab");
    };
    let ((joined, opened), entry) = start("no-such-workspace", "thread-2");
    assert!(
        matches!(joined, Start::There(there) if there == running),
        "the refused tab joins the running session"
    );
    assert!(matches!(opened, Some(Ok(_))) && entry.is_none());
    let sessions = client
        .session_list(WAIT)
        .expect("the server lists its sessions")
        .sessions;
    let resumed = sessions
        .iter()
        .filter(|session| session.resume.as_deref() == Some(CONVERSATION));
    assert_eq!(resumed.count(), 1, "one agent works on the conversation");
}
