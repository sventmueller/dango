use super::*;
use ide_thread::{HookOutcome, Notice, Thought, ThreadId, ToolCall, ToolKind, Update, UserMessage};

fn hook(thread: &mut Thread, id: &str, outcome: HookOutcome) {
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some(format!("hook:{id}")),
        at: std::time::UNIX_EPOCH,
        entry: EntryKind::Notice(Notice::Hook {
            id: id.into(),
            name: "PostToolUse:Bash".into(),
            event: "PostToolUse".into(),
            output: String::new(),
            exit_code: None,
            outcome,
        }),
    });
}

fn prompt(thread: &mut Thread) {
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: None,
        at: std::time::UNIX_EPOCH,
        entry: EntryKind::UserMessage(UserMessage::default()),
    });
}

#[test]
fn hooks_that_ran_fine_get_no_row_before_or_after_a_prompt() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    hook(&mut thread, "start", HookOutcome::Success);
    hook(&mut thread, "failed", HookOutcome::Error);
    assert_eq!(shown(&thread, false).len(), 1, "only the failed hook shows");
    prompt(&mut thread);
    hook(&mut thread, "a", HookOutcome::Success);
    hook(&mut thread, "b", HookOutcome::Success);
    assert_eq!(shown(&thread, false).len(), 2, "the failed hook and the prompt");
}

#[test]
fn running_hooks_get_no_row_until_they_fail() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    prompt(&mut thread);
    hook(&mut thread, "b", HookOutcome::Running);
    assert_eq!(shown(&thread, false).len(), 1);
    hook(&mut thread, "b", HookOutcome::Success);
    assert_eq!(shown(&thread, false).len(), 1);
    hook(&mut thread, "c", HookOutcome::Running);
    assert_eq!(shown(&thread, false).len(), 1);
    hook(&mut thread, "c", HookOutcome::Error);
    assert_eq!(shown(&thread, false).len(), 2);
}

fn put(thread: &mut Thread, key: Option<&str>, lane: Lane, entry: EntryKind) -> EntryId {
    let count = thread.entries(&lane).len();
    thread.apply(Update::Put {
        lane: lane.clone(),
        key: key.map(str::to_string),
        at: std::time::UNIX_EPOCH,
        entry,
    });
    let entries = thread.entries(&lane);
    entries.get(count).or(entries.last()).unwrap().id
}

fn thought(text: &str) -> EntryKind {
    EntryKind::Thought(Thought {
        text: text.into(),
        duration: None,
        streaming: true,
    })
}

fn inserted(id: EntryId, index: usize) -> Change {
    Change::Inserted {
        lane: Lane::Main,
        id,
        index,
    }
}

#[test]
fn an_entry_at_the_end_is_appended_and_one_that_goes_loses_its_row() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    prompt(&mut thread);
    let mut entries = Entries::new(Arc::new(thread.clone()));
    let id = put(&mut thread, Some("a"), Lane::Main, thought("one"));
    let taken = entries.take(Arc::new(thread.clone()), &[inserted(id, 1)]);
    assert!(taken.structural && taken.appended && taken.gone.is_empty());
    assert_eq!((entries.rows().len(), entries.row_of(id)), (2, Some(1)));

    let empty = Thread::new(ThreadId::from("t"), "test", "/tmp");
    let taken = entries.take(Arc::new(empty), &[Change::Cleared]);
    assert!(taken.structural && !taken.appended);
    assert_eq!(taken.gone.len(), 2);
    assert_eq!(entries.row_of(id), None);
}

#[test]
fn a_changed_entry_keeps_the_rows_and_takes_its_new_state() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    prompt(&mut thread);
    let id = put(&mut thread, Some("a"), Lane::Main, thought("one"));
    let mut entries = Entries::new(Arc::new(thread.clone()));
    put(&mut thread, Some("a"), Lane::Main, thought("one two"));
    let taken = entries.take(Arc::new(thread.clone()), &[Change::Updated { lane: Lane::Main, id }]);
    assert!(!taken.structural && taken.appended);
    assert_eq!(taken.changed, HashSet::from([1]));
    assert!(Arc::ptr_eq(entries.at(1).unwrap(), &thread.entries(&Lane::Main)[1]));
}

#[test]
fn the_focus_view_hides_thoughts_also_those_that_come_later() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    prompt(&mut thread);
    let first = put(&mut thread, Some("a"), Lane::Main, thought("one"));
    let mut entries = Entries::new(Arc::new(thread.clone()));
    assert_eq!(entries.set_focus(true), vec![first]);
    let second = put(&mut thread, Some("b"), Lane::Main, thought("two"));
    let taken = entries.take(Arc::new(thread), &[inserted(second, 2)]);
    assert!(taken.appended);
    assert_eq!(entries.rows().len(), 1);
    assert!(entries.set_focus(false).is_empty());
    assert_eq!(entries.row_of(second), Some(2));
}

#[test]
fn what_a_subagent_does_changes_the_row_of_the_call_that_started_it() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    prompt(&mut thread);
    let call = EntryKind::ToolCall(ToolCall::new("call", "Task", ToolKind::Other));
    put(&mut thread, Some("call"), Lane::Main, call);
    let lane = Lane::Subagent("call".into());
    put(&mut thread, Some("inner"), lane, thought("look"));
    let mut entries = Entries::new(Arc::new(thread.clone()));
    assert_eq!(entries.owner_row("inner"), Some(1), "found through its lane");
    let taken = entries.take(Arc::new(thread), &[Change::Subagent("call".into())]);
    assert!(!taken.structural && taken.changed.is_empty());
    assert_eq!(taken.owners, HashSet::from([1]));
}
