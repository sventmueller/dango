use std::time::Duration;

use ide_companion::Workspace;

use super::super::samples::session;
use super::*;

struct Snapshot {
    workspaces: Vec<Workspace>,
    sessions: Vec<Session>,
}

impl Source for Snapshot {
    fn workspaces(&self) -> Vec<Workspace> {
        self.workspaces.clone()
    }

    fn sessions(&self, workspace: &str) -> Vec<Session> {
        (self.sessions.iter())
            .filter(|session| session.workspace == workspace)
            .cloned()
            .collect()
    }
}

fn snapshot(trusted: bool, sessions: Vec<Session>) -> Snapshot {
    Snapshot {
        workspaces: vec![Workspace {
            id: "w".into(),
            name: "App".into(),
            path: "~/app".into(),
            mac: "Mac".into(),
            remote: None,
            agents: Vec::new(),
            trusted,
            runs_untrusted: false,
            orders: true,
            git: None,
            ci: None,
            served: None,
        }],
        sessions,
    }
}

/// Session `id` of server tab `t`, which runs while it names a thread.
fn tab(id: &str, runs: bool) -> Session {
    Session {
        tab: Some("t".into()),
        thread: runs.then(|| "th".into()),
        ..session(id)
    }
}

#[test]
fn a_tab_closed_elsewhere_takes_no_more_prompts_until_it_is_listed_again() {
    let now = Instant::now();
    let mut listing = Listing::default();
    assert_eq!(
        listing.changed("s", &snapshot(true, vec![tab("s", true)]), false, now),
        Change::Nothing
    );
    let without = snapshot(true, vec![session("other")]);
    assert_eq!(listing.changed("s", &without, false, now), Change::Closed);
    assert_eq!(listing.changed("s", &without, false, now), Change::Nothing, "said once");
    assert!(listing.closed() && !listing.takes_prompts());
    assert_eq!(listing.word(Some(Status::Running)).as_deref(), Some("geschlossen"));
    assert_eq!(listing.blank().map(|blank| blank.symbol), Some("xmark.circle"));
    assert_eq!(
        listing.changed("s", &snapshot(true, vec![tab("s", true)]), false, now),
        Change::Redraw
    );
    assert!(listing.takes_prompts() && listing.blank().is_none());
}

#[test]
fn a_server_that_does_not_answer_closes_nothing() {
    let now = Instant::now();
    let mut listing = Listing::default();
    listing.changed("s", &snapshot(true, vec![tab("s", true)]), false, now);
    let silent = Snapshot {
        workspaces: Vec::new(),
        sessions: Vec::new(),
    };
    assert_eq!(listing.changed("s", &silent, false, now), Change::Nothing);
    assert!(listing.takes_prompts());
}

#[test]
fn a_thread_its_server_renames_is_followed() {
    let now = Instant::now();
    let mut listing = Listing::default();
    listing.changed("s", &snapshot(true, vec![tab("s", true)]), false, now);
    let renamed = snapshot(true, vec![tab("s2", false)]);
    assert_eq!(listing.changed("s", &renamed, false, now), Change::Follow("s2".into()));
    assert_eq!(listing.last().map(|session| session.id.as_str()), Some("s2"));
    assert_eq!(listing.tab(), Some("t"));
    assert_eq!(
        listing.word(None).as_deref(),
        Some("gestoppt"),
        "it takes in how the new one stands"
    );
}

#[test]
fn an_older_mac_s_only_new_thread_is_followed_only_while_a_prompt_waits() {
    let now = Instant::now();
    let mut listing = Listing::default();
    listing.changed("m-1", &snapshot(true, vec![session("m-1")]), false, now);
    let renamed = snapshot(true, vec![session("m-2")]);
    assert_eq!(listing.changed("m-1", &renamed, false, now), Change::Nothing);
    assert_eq!(
        listing.changed("m-1", &renamed, true, now),
        Change::Follow("m-2".into())
    );
}

#[test]
fn a_thread_no_snapshot_listed_yet_stays_as_it_is() {
    let mut listing = Listing::default();
    let other = snapshot(true, vec![session("other")]);
    assert_eq!(listing.changed("s", &other, true, Instant::now()), Change::Nothing);
    assert!(listing.last().is_none() && listing.takes_prompts());
}

#[test]
fn a_tab_in_an_untrusted_folder_takes_no_prompt_and_says_why() {
    let mut listing = Listing::default();
    let locked = snapshot(false, vec![tab("s", false)]);
    assert_eq!(listing.changed("s", &locked, false, Instant::now()), Change::Redraw);
    assert!(!listing.takes_prompts() && !listing.closed());
    assert_eq!(
        listing.word(Some(Status::Running)).as_deref(),
        Some("Ordner nicht vertraut")
    );
    let blank = listing.blank().expect("a reason");
    assert_eq!(blank.more, "Claude startet nur in einem vertrauten Arbeitsbereich.");
}

#[test]
fn a_thread_the_iphone_still_opens_shows_as_stopped_only_once_patience_ran_out() {
    let now = Instant::now();
    let mut listing = Listing::default();
    let stopped = |listing: &mut Listing, at| listing.listed(&tab("s", false), HashSet::new(), true, at);
    assert!(stopped(&mut listing, now));
    assert!(listing.starting(now));
    assert!(!stopped(&mut listing, now + Duration::from_secs(1)));
    assert_eq!(listing.word(None), None);
    assert!(stopped(&mut listing, now + PATIENCE));
    assert_eq!(listing.word(Some(Status::Idle)).as_deref(), Some("gestoppt"));
    assert_eq!(
        listing.word(Some(Status::Running)),
        None,
        "the thread's own status says more"
    );
}
