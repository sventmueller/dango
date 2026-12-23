use super::*;
use crate::source::Source;
use crate::{Agent, AgentChoice};
use ide_thread::{
    Activity, AgentMessage, BackgroundItem, BackgroundKind, EntryKind, Lane, OutputTail, TaskStatus, ThreadId,
    ToolCall, ToolKind, ToolStatus, Update,
};

/// A tab's state on a thread that `updates` led to.
fn tab(updates: Vec<Update>) -> State {
    let mut thread = Thread::new(ThreadId::new(), "claude", "/p");
    thread.apply_all(updates);
    let idle = Arc::new(Thread::new(thread.id().clone(), "claude", "/p"));
    let mut state = State::new(&Agent::Claude, Source::Idle, idle, AgentChoice::default());
    state.absorbed(Arc::new(thread));
    state
}

/// What the tab does as its session reports `updates`.
fn news(state: &mut State, updates: Vec<Update>, acp: bool) -> Vec<Step> {
    let mut thread = state.thread().as_ref().clone();
    let changes = thread.apply_all(updates);
    take_in(state, Arc::new(thread), &changes, acp)
}

fn shell(status: TaskStatus) -> Update {
    Update::Background(vec![BackgroundItem {
        id: "b".into(),
        kind: BackgroundKind::Shell,
        label: "work".into(),
        status,
        started: None,
        ended: None,
        tool_call: None,
        parent: None,
        output: OutputTail::default(),
        is_backgrounded: true,
        ambient: false,
    }])
}

fn put(key: &str, entry: EntryKind) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key.into()),
        at: std::time::UNIX_EPOCH,
        entry,
    }
}

fn reply() -> Update {
    put(
        "m",
        EntryKind::AgentMessage(AgentMessage {
            markdown: "hello".into(),
            streaming: true,
        }),
    )
}

/// The place of `step` among `steps`.
fn place(steps: &[Step], step: Step) -> usize {
    let found = steps.iter().position(|other| *other == step);
    found.unwrap_or_else(|| panic!("{step:?} is missing in {steps:?}"))
}

#[test]
fn a_turn_that_ends_shows_itself_before_it_sends_the_queue_and_is_recorded_after() {
    let mut state = tab(vec![Update::Status(Status::Running)]);
    let steps = news(&mut state, vec![Update::Status(Status::Idle)], false);
    let (before, now) = (Status::Running, Status::Idle);
    assert_eq!(
        steps,
        [
            Step::KeepConfirmed,
            Step::ShowEntries,
            Step::ShowState(Reach::All),
            Step::AnswerPlanPlus,
            Step::StatusMoved { before, now },
            Step::WorkMoved {
                before: true,
                now: false,
                delegating: false
            },
            Step::Persist,
            Step::ShowWork { sessions: false },
            Step::ThreadChanged,
        ]
    );
    assert_eq!(state.status(), Status::Idle, "the state holds the news already");
}

#[test]
fn a_turn_that_begins_keeps_the_tab_awake_and_starts_its_running_times() {
    let mut state = tab(Vec::new());
    let steps = news(&mut state, vec![Update::Status(Status::Running)], false);
    assert_eq!(steps.first(), Some(&Step::StayAwake));
    assert!(place(&steps, Step::Persist) < place(&steps, Step::Tick));
    assert!(!steps.contains(&Step::SendQueued));
}

#[test]
fn streamed_text_leaves_all_but_the_timeline_alone_unless_its_first_row_appears() {
    let mut state = tab(vec![Update::Status(Status::Running), reply()]);
    let append = Update::Append {
        key: "m".into(),
        text: " world".into(),
    };
    let steps = news(&mut state, vec![append], false);
    assert_eq!(
        steps,
        [
            Step::StayAwake,
            Step::KeepConfirmed,
            Step::ShowEntries,
            Step::ShowState(Reach::IfRowsAppeared { status: false }),
            Step::AnswerPlanPlus,
            Step::WorkMoved {
                before: true,
                now: true,
                delegating: false
            },
            Step::Tick,
            Step::ThreadChanged,
        ]
    );
}

#[test]
fn news_without_changes_shows_everything_anew() {
    let mut state = tab(Vec::new());
    let steps = news(&mut state, Vec::new(), false);
    assert!(steps.contains(&Step::ShowState(Reach::All)));
}

#[test]
fn a_compaction_outside_a_turn_sends_the_queue_itself_after_the_queue_shows() {
    let mut state = tab(vec![Update::Activity(Some(Activity::Compacting))]);
    let steps = news(&mut state, vec![Update::Activity(None)], false);
    assert!(
        !steps.iter().any(|step| matches!(step, Step::StatusMoved { .. })),
        "no status says that it ended"
    );
    assert_eq!(place(&steps, Step::ShowQueue) + 1, place(&steps, Step::SendQueued));
}

#[test]
fn a_compaction_within_a_turn_leaves_the_queue_to_the_end_of_the_turn() {
    let mut state = tab(vec![
        Update::Status(Status::Running),
        Update::Activity(Some(Activity::Compacting)),
    ]);
    let steps = news(&mut state, vec![Update::Activity(None)], false);
    assert!(steps.contains(&Step::ShowQueue) && !steps.contains(&Step::SendQueued));
    let ended = vec![Update::Status(Status::Idle)];
    assert!(!news(&mut state, ended, false).contains(&Step::SendQueued));
}

#[test]
fn a_compaction_the_user_asked_for_counts_as_work_until_it_shows() {
    let mut state = tab(Vec::new());
    state.set_compact_asked(true);
    let steps = news(&mut state, vec![Update::Activity(Some(Activity::Compacting))], false);
    assert!(!steps.contains(&Step::ShowQueue), "it showed as compacting before");
    assert!(news(&mut state, vec![Update::Activity(None)], false).contains(&Step::SendQueued));
}

#[test]
fn only_a_resting_acp_agent_takes_the_last_picks_and_before_the_tab_shows_them() {
    let running = || tab(vec![Update::Status(Status::Running)]);
    let idle = || vec![Update::Status(Status::Idle)];
    let steps = news(&mut running(), idle(), true);
    assert!(place(&steps, Step::KeepConfirmed) < place(&steps, Step::ApplyPicks));
    assert!(place(&steps, Step::ApplyPicks) < place(&steps, Step::ShowState(Reach::All)));
    assert!(!news(&mut running(), idle(), false).contains(&Step::ApplyPicks));
    assert!(!news(&mut tab(Vec::new()), idle(), true).contains(&Step::ApplyPicks));
}

#[test]
fn background_work_keeps_a_resting_tab_awake_and_moves_its_mark() {
    let mut state = tab(Vec::new());
    let steps = news(&mut state, vec![shell(TaskStatus::Running)], false);
    assert_eq!(steps.first(), Some(&Step::StayAwake));
    let began = Step::WorkMoved {
        before: false,
        now: true,
        delegating: true,
    };
    assert_eq!(place(&steps, Step::ShowMark) + 1, place(&steps, began));
    assert!(!steps.contains(&Step::Tick), "its turn rests");
    let steps = news(&mut state, vec![shell(TaskStatus::Completed)], false);
    assert!(!steps.contains(&Step::StayAwake) && steps.contains(&Step::ShowMark));
}

#[test]
fn a_new_title_is_shown_and_recorded_without_a_turn() {
    let mut state = tab(Vec::new());
    let steps = news(&mut state, vec![Update::Title("Fix the build".into())], false);
    assert!(place(&steps, Step::ShowState(Reach::All)) < place(&steps, Step::Persist));
}

#[test]
fn an_ended_edit_is_told_before_the_requests_after_it_are_answered() {
    let mut state = tab(vec![Update::Status(Status::Running)]);
    let mut call = ToolCall::new("toolu", "Edit", ToolKind::Edit);
    call.status = ToolStatus::Completed;
    let steps = news(&mut state, vec![put("tool", EntryKind::ToolCall(call))], false);
    assert_eq!(place(&steps, Step::ToolEnded) + 1, place(&steps, Step::AnswerPlanPlus));
}
