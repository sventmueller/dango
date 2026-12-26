use ide_terminal::event::ProgressState;

use super::*;

const VIEW: u64 = 1;
const TAB: TabId = TabId::new(3);

/// Terminals with view `VIEW` in tab `TAB`, working in `/work`, whose settings want suggestions.
fn terminals() -> Terminals {
    let terminals = Terminals::default();
    let mut config = Config::default();
    config.input.suggestions = true;
    *terminals.config.borrow_mut() = Some(Rc::new(config));
    terminals.shells.borrow_mut().insert(
        VIEW,
        Shell {
            tab: TAB,
            passing: false,
            banner: Weak::default(),
            cover: Weak::default(),
            folder: PathBuf::from("/work"),
            branch: None,
            running: None,
            previous: None,
            previous_exit: None,
            progress: None,
            waits: false,
        },
    );
    terminals
}

fn waiting(terminals: &Terminals) -> Vec<Entry> {
    match &*terminals.history.borrow() {
        Kept::Reading(waiting) => waiting.clone(),
        Kept::Unread | Kept::Read(_) => panic!("the history is not being read"),
    }
}

#[test]
fn a_finished_command_is_the_one_before_the_next_and_waits_for_the_history_being_read() {
    let terminals = terminals();
    *terminals.history.borrow_mut() = Kept::Reading(Vec::new());
    terminals.started(VIEW, Some(" cargo test ".into()));
    assert_eq!(
        terminals.shell_of_tab(TAB),
        Some((Some(" cargo test ".into()), None, PathBuf::from("/work")))
    );
    terminals.finished(VIEW, Some(101));
    assert_eq!(
        terminals.shell_of_tab(TAB),
        Some((None, Some(101), PathBuf::from("/work")))
    );
    terminals.started(VIEW, Some("cargo fmt".into()));
    terminals.finished(VIEW, Some(0));
    let entries = waiting(&terminals);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].line, "cargo test", "the line without the spaces around it");
    assert_eq!(entries[0].exit_code, Some(101));
    assert_eq!(entries[1].previous.as_deref(), Some("cargo test"));
}

#[test]
fn a_command_that_never_started_or_a_view_unknown_leaves_nothing_in_the_history() {
    let terminals = terminals();
    *terminals.history.borrow_mut() = Kept::Reading(Vec::new());
    terminals.finished(VIEW, Some(0));
    terminals.started(99, Some("ls".into()));
    terminals.finished(99, Some(0));
    assert!(waiting(&terminals).is_empty());
    assert_eq!(terminals.shell_of_tab(TabId::new(99)), None);
    assert_eq!(terminals.tab_of(VIEW), Some(TAB));
    assert_eq!(terminals.tab_of(99), None);
}

#[test]
fn without_a_history_read_nothing_is_suggested_and_once_read_the_commands_that_waited_are_in_it() {
    let terminals = terminals();
    terminals.started(VIEW, Some("cargo build".into()));
    terminals.finished(VIEW, Some(0));
    assert!(
        matches!(*terminals.history.borrow(), Kept::Unread),
        "an unread history keeps nothing"
    );
    *terminals.history.borrow_mut() = Kept::Reading(Vec::new());
    terminals.started(VIEW, Some("cargo check".into()));
    terminals.finished(VIEW, Some(0));
    assert_eq!(
        terminals.suggest(VIEW, "cargo c"),
        None,
        "nothing while the history is read"
    );
    terminals.history_read(History::in_memory());
    assert_eq!(terminals.suggest(VIEW, "cargo c").as_deref(), Some("cargo check"));
    assert_eq!(terminals.suggest(99, "cargo c"), None, "an unknown view");
}

#[test]
fn the_context_of_a_view_is_its_folder_branch_and_the_command_before() {
    let terminals = terminals();
    terminals.branch_read(VIEW, Path::new("/work"), Some("main".into()));
    terminals.branch_read(VIEW, Path::new("/elsewhere"), Some("other".into()));
    terminals.started(VIEW, Some("make".into()));
    terminals.finished(VIEW, Some(2));
    let context = terminals.context(VIEW).unwrap();
    assert_eq!(context.folder, PathBuf::from("/work"));
    assert_eq!(
        context.branch.as_deref(),
        Some("main"),
        "a branch of another folder came too late"
    );
    assert_eq!(context.previous.as_deref(), Some("make"));
    assert_eq!(context.exit_code, Some(2));
    terminals.started(VIEW, None);
    terminals.finished(VIEW, Some(0));
    let unnamed = terminals.context(VIEW).unwrap();
    assert_eq!(
        (unnamed.previous, unnamed.exit_code),
        (None, None),
        "after a command without a name"
    );
    let mut off = Config::default();
    off.input.suggestions = false;
    *terminals.config.borrow_mut() = Some(Rc::new(off));
    assert!(terminals.context(VIEW).is_none(), "the settings want no suggestions");
}

#[test]
fn progress_and_the_red_dot_say_whether_they_changed() {
    let terminals = terminals();
    let half = Progress {
        state: ProgressState::Normal,
        percent: Some(50),
    };
    assert!(terminals.set_progress(VIEW, Some(half)));
    assert!(!terminals.set_progress(VIEW, Some(half)));
    assert!(terminals.set_progress(VIEW, None));
    assert!(!terminals.set_progress(99, Some(half)), "an unknown view");
    assert!(terminals.set_waits(VIEW, true));
    assert!(!terminals.set_waits(VIEW, true));
    assert!(terminals.set_waits(VIEW, false));
    assert!(!terminals.set_waits(99, true));
}

#[test]
fn a_passing_tab_is_marked_and_the_shortcut_note_tells_what_it_was() {
    let terminals = terminals();
    terminals.set_passing(VIEW);
    terminals.set_passing(99);
    assert!(terminals.shells.borrow()[&VIEW].passing);
    assert!(!terminals.note_shortcuts(true));
    assert!(terminals.note_shortcuts(false));
    assert!(terminals.banner_of(VIEW).is_none(), "the banner went with its view");
    assert!(terminals.config().input.suggestions, "the settings in force");
}
