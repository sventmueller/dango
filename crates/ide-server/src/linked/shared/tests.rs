use ide_central::wire::{NextEntry, RunningEntry, RunningKind, WaitingEntry, WaitsFor};

use super::*;

fn place(project: &str, thread: Option<&str>) -> EntryPlace {
    EntryPlace {
        workspace: project.into(),
        project: format!("the name of {project}"),
        tab: Some("tab-id".into()),
        thread: thread.map(str::to_owned),
        ..EntryPlace::default()
    }
}

fn waiting(project: &str, title: &str, thread: Option<&str>) -> WaitingEntry {
    WaitingEntry {
        id: "entry-id".into(),
        why: WaitsFor::Question,
        title: title.into(),
        detail: "May I read /home/me/notes?".into(),
        agent: Some("agent-name".into()),
        since: Some(5),
        place: place(project, thread),
    }
}

fn running(project: &str, title: &str) -> RunningEntry {
    RunningEntry {
        id: "entry-id".into(),
        what: RunningKind::Thread,
        title: title.into(),
        detail: "cargo run --secret".into(),
        agent: Some("agent-name".into()),
        since: None,
        place: place(project, Some("thread-id")),
    }
}

#[test]
fn titles_conditions_counts_and_times_are_told_and_nothing_else() {
    let overview = CentralOverview {
        waiting: vec![waiting("a", "Ask", Some("thread-id"))],
        running: vec![running("a", "Build"), running("b", "Other")],
        next: vec![NextEntry {
            id: "entry-id".into(),
            title: "Nightly".into(),
            due: 9,
            place: place("a", None),
        }],
        ..CentralOverview::default()
    };
    let states = told(&overview, &|_| false);
    let a = &states["a"];
    assert_eq!((a.waiting, a.running), (1, 1));
    let entries: Vec<_> = (a.entries.iter())
        .map(|entry| (entry.title.as_str(), entry.condition, entry.time))
        .collect();
    assert_eq!(
        entries,
        [
            ("Ask", Condition::Waiting, Some(5)),
            ("Build", Condition::Running, None),
            ("Nightly", Condition::Planned, Some(9)),
        ]
    );
    let text = serde_json::to_string(&states).expect("json");
    for hidden in [
        "notes",
        "secret",
        "agent-name",
        "thread-id",
        "tab-id",
        "entry-id",
        "the name of",
    ] {
        assert!(!text.contains(hidden), "{hidden} got out: {text}");
    }
}

#[test]
fn a_private_thread_is_called_a_thread_and_nothing_more() {
    let overview = CentralOverview {
        waiting: vec![
            waiting("a", "The diagnosis", Some("private")),
            waiting("a", "The parser", Some("open")),
        ],
        ..CentralOverview::default()
    };
    let states = told(&overview, &|thread| thread == "private");
    let titles: Vec<_> = states["a"].entries.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(titles, [PRIVATE, "The parser"]);
    assert_eq!(states["a"].waiting, 2, "it still counts");
}

#[test]
fn many_entries_are_counted_and_the_first_of_them_told() {
    let many = MOST + 3;
    let overview = CentralOverview {
        waiting: vec![waiting("a", &"x".repeat(LONGEST + 50), None); many],
        ..CentralOverview::default()
    };
    let state = &told(&overview, &|_| false)["a"];
    assert_eq!((state.waiting as usize, state.entries.len()), (many, MOST));
    assert_eq!(state.entries[0].title.chars().count(), LONGEST);
}
