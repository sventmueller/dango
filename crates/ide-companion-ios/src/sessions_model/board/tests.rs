use ide_companion::outbox::Note;
use ide_companion::{Action, Command, Demo, Publication, Snapshot, Snapshots};

use super::super::samples::{agent, terminal};
use super::*;
use crate::pending::PATIENCE;

fn workspace() -> Workspace {
    Demo.workspaces().into_iter().find(|w| w.id == "app").unwrap()
}

/// The snapshots with `workspace` and `sessions` on one server.
fn source(workspace: Workspace, sessions: Vec<Session>) -> Snapshots {
    let publication = Publication {
        record: "mac-a".into(),
        modified: 1.0,
        snapshot: Snapshot {
            workspaces: vec![workspace],
            sessions,
            ..Snapshot::default()
        },
    };
    Snapshots::active(&[publication], 1.0, "")
}

fn board(sessions: Vec<Session>) -> Board {
    Board::new(&workspace(), sessions)
}

fn titles(board: &Board) -> Vec<&str> {
    (board.sections.iter())
        .flat_map(|(_, sessions)| sessions.iter().map(|session| session.title.as_str()))
        .collect()
}

fn new_thread(id: &str, note: Option<Note>) -> Entry {
    let command = Command {
        id: id.into(),
        sent: 0.0,
        action: Action::NewThread {
            workspace: "app".into(),
            agent: "claude".into(),
            images: Vec::new(),
            prompt: Some("Fix it".into()),
        },
        spoken: false,
    };
    Entry {
        note,
        ..Entry::new(command, Vec::new())
    }
}

#[test]
fn only_the_rows_that_changed_load_again() {
    let now = Instant::now();
    let mut board = board(vec![agent("a"), agent("b"), terminal("t")]);
    assert_eq!(
        (board.sections(), board.rows(PROJECT), board.rows(1), board.rows(9)),
        (3, 3, 2, 0)
    );
    let same = board.update(&source(workspace(), vec![agent("a"), agent("b"), terminal("t")]), now);
    assert_eq!((same.redraw, same.copy), (Redraw::Nothing, false));
    let busy = Session {
        status: Status::Running,
        ..agent("b")
    };
    let changed = board.update(&source(workspace(), vec![agent("a"), busy, terminal("t")]), now);
    assert_eq!(changed.redraw, Redraw::Rows(vec![(1, 1)]));
    let fewer = board.update(&source(workspace(), vec![agent("a"), terminal("t")]), now);
    assert_eq!(fewer.redraw, Redraw::Everything);
}

#[test]
fn a_changed_working_copy_and_ci_load_the_projects_rows_again() {
    let now = Instant::now();
    let mut board = board(vec![agent("a")]);
    let mut changed = workspace();
    changed.git.as_mut().unwrap().changes = 9;
    let update = board.update(&source(changed.clone(), vec![agent("a")]), now);
    assert!(update.copy);
    assert_eq!(
        update.redraw,
        Redraw::Rows(vec![(PROJECT, 0), (PROJECT, 1), (PROJECT, 2)])
    );
    changed.ci = None;
    let update = board.update(&source(changed, vec![agent("a")]), now);
    assert!(!update.copy);
    assert_eq!(update.redraw, Redraw::Everything, "a row went");
    assert_eq!(board.place("ci"), None);
}

#[test]
fn a_server_that_leaves_the_workspace_out_keeps_its_project() {
    let mut board = board(vec![agent("a")]);
    let update = board.update(&Snapshots::default(), Instant::now());
    assert_eq!((update.redraw, update.copy), (Redraw::Everything, false));
    assert_eq!((board.sections(), board.rows(PROJECT)), (1, 3));
}

#[test]
fn an_ended_session_goes_at_once_and_comes_back_when_the_server_refuses() {
    let now = Instant::now();
    let mut board = board(vec![agent("a"), agent("b")]);
    board.end("a");
    board.redraw(now);
    board.update(&source(workspace(), vec![agent("a"), agent("b")]), now);
    assert_eq!(titles(&board), ["b"], "a listing from before the command");
    board.not_ended("a");
    board.redraw(now);
    assert_eq!(titles(&board), ["a", "b"]);
}

#[test]
fn a_tapped_row_opens_its_thread_once_and_only_when_it_is_there() {
    let now = Instant::now();
    let mut board = board(vec![agent("a")]);
    let row = board.ask("Fix it", "claude", now);
    board.sent(&row, "c-1");
    board.redraw(now);
    let waiting = board.shown(&row).cloned().unwrap();
    assert_eq!(
        board.line(&waiting, Some("box")),
        (awaited_line(Status::Running, Some("box")), false)
    );
    assert_eq!(board.tap(&waiting), None);
    let update = board.update(&source(workspace(), vec![agent("a"), agent("n")]), now);
    assert_eq!(update.open.map(|session| session.id), Some("n".into()));
    assert_eq!(titles(&board), ["a", "n"]);
    let again = board.update(&source(workspace(), vec![agent("a"), agent("n")]), now);
    assert_eq!(again.open, None);
}

#[test]
fn a_row_the_server_already_has_a_tab_for_opens_it_and_gives_way_once_answered() {
    let now = Instant::now();
    let mut board = board(Vec::new());
    let row = board.ask("Fix it", "claude", now);
    board.sent(&row, "c-1");
    let tab = Session {
        tab: Some("t1".into()),
        ..agent("n")
    };
    board.update(&source(workspace(), vec![tab]), now);
    assert_eq!(titles(&board), ["Fix it"], "the tab shows as its row only");
    assert!(board.starts("n"));
    let waiting = board.shown(&row).cloned().unwrap();
    assert!(board.line(&waiting, None).1);
    assert!(matches!(board.tap(&waiting), Some(Tap::Open(session)) if session.id == "n"));
    assert_eq!(
        board.heard("c-1", &Delivery::Delivered, None, 1.0),
        Heard::Opened(row.clone())
    );
    assert_eq!(board.opened(&row), None, "nobody waits for it");
    board.redraw(now);
    assert_eq!(titles(&board), ["n"]);
}

#[test]
fn a_row_that_waited_too_long_goes_with_a_tap_as_its_command_may_still_open_it() {
    let now = Instant::now();
    let mut board = board(Vec::new());
    let row = board.ask("Fix it", "claude", now);
    board.sent(&row, "c-1");
    board.redraw(now + PATIENCE);
    let late = board.shown(&row).cloned().unwrap();
    assert_eq!(board.tap(&late), Some(Tap::Unopened(row.clone())));
    assert!(!board.explain(&row, Some(&new_thread("c-1", None)), 1.0));
    board.redraw(now);
    assert!(titles(&board).is_empty());
}

#[test]
fn a_refused_thread_keeps_its_row_with_the_reason_until_the_user_decides() {
    let mut board = board(Vec::new());
    let refused = new_thread("c-1", Some(Note::Refused("no agent".into())));
    let outcome = Delivery::Refused("no agent".into());
    let heard = board.heard("c-1", &outcome, Some((&refused, "Fix it")), 1.0);
    let Heard::Unopened(row) = heard else {
        panic!("its row is restored: {heard:?}");
    };
    let why = tf("Abgelehnt: {}", &["no agent"]);
    assert_eq!(board.failure(&row), Some(("c-1".into(), why)));
    assert!(board.explain(&row, Some(&refused), 1.0));
    board.again(&row);
    assert_eq!((board.failure(&row), board.command(&row)), (None, Some("c-1".into())));
}

#[test]
fn an_answer_for_another_workspaces_thread_changes_nothing_here() {
    let mut board = board(Vec::new());
    let mut elsewhere = new_thread("c-1", None);
    if let Action::NewThread { workspace, .. } = &mut elsewhere.command.action {
        *workspace = "other".into();
    }
    let outcome = Delivery::Refused("no".into());
    assert_eq!(
        board.heard("c-1", &outcome, Some((&elsewhere, "x")), 1.0),
        Heard::Nothing
    );
    assert_eq!(board.heard("c-1", &Delivery::Delivered, None, 1.0), Heard::Nothing);
    assert_eq!(board.restore(&elsewhere, "x", 1.0), None);
    assert_eq!(board.redraw(Instant::now()), Redraw::Nothing);
}

#[test]
fn a_thread_from_the_outbox_gets_its_row_back_unless_the_server_lists_it() {
    let opened = Session {
        command: Some("c-1".into()),
        ..agent("n")
    };
    let mut board = board(vec![opened]);
    assert_eq!(board.restore(&new_thread("c-1", None), "Fix it", 1.0), None);
    let (row, failed) = board.restore(&new_thread("c-2", None), "Fix it", 1.0).unwrap();
    assert!(!failed);
    assert_eq!(board.command(&row).as_deref(), Some("c-2"));
    let closed = new_thread("c-3", Some(Note::Refused("no".into())));
    assert!(matches!(board.restore(&closed, "Fix it", 1.0), Some((_, true))));
}

#[test]
fn nothing_opens_in_a_folder_that_lost_its_trust() {
    let now = Instant::now();
    let tab = Session {
        tab: Some("t1".into()),
        ..agent("a")
    };
    let mut board = board(vec![tab.clone()]);
    assert_eq!(board.tap(&tab), Some(Tap::Open(tab.clone())));
    let untrusted = Workspace {
        trusted: false,
        runs_untrusted: false,
        ..workspace()
    };
    board.update(&source(untrusted, vec![tab.clone()]), now);
    assert!(!board.runs());
    assert_eq!(board.tap(&tab), Some(Tap::Locked(tab.clone())));
    let mut stopped = terminal("m-x1");
    stopped.tab = Some("1".into());
    board.runs = true;
    assert_eq!(board.tap(&stopped), None, "a stopped terminal has no screen");
}

#[test]
fn rows_and_paths_name_the_same_sessions() {
    let running = Session {
        status: Status::Running,
        detail: "cargo test".into(),
        ..terminal("t")
    };
    let board = board(vec![running, agent("a")]);
    let kinds: Vec<Option<Kind>> = (0..board.sections()).map(|section| board.kind(section)).collect();
    assert_eq!(kinds.len(), 3);
    assert_eq!(kinds[PROJECT], None);
    for (section, kind) in kinds.into_iter().enumerate().skip(1) {
        let session = board.session(section, 0).expect("each kind has one");
        assert_eq!(kind, Some(session.kind));
        assert_eq!(board.shown(&session.id), Some(session));
        assert_eq!(board.session(section, 1), None);
    }
    assert!(board.project(0).is_some() && board.project(9).is_none());
    assert_eq!(board.ids(), HashSet::from(["a".to_owned(), "t".to_owned()]));
    assert_eq!(board.command_in("t").as_deref(), Some("cargo test"));
    assert_eq!((board.command_in("a"), board.command_in("gone")), (None, None));
}
