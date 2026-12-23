//! Which parts of the app observe a change; streaming text only invalidates its timeline row.

use std::cell::RefCell;

use ide_agent_host::finish::delegates;
use ide_thread::{Change, EntryKind, Field, Lane, Status, Thread, ToolCall, ToolKind, ToolStatus};
use ide_ui_common::workspace_host::AgentStatus;

use crate::model::State;

#[derive(Default)]
pub struct Refresh {
    pub controls: bool,
    pub status: bool,
    pub plans: bool,
    /// Whether the lists of the session's work, subagents and background work, may have changed.
    pub overview: bool,
    /// Whether the Agents panel builds its session list again; a new title arrives with the write of the index.
    pub sessions: bool,
    /// Whether a tool that may have changed files ended.
    pub tool_ended: bool,
}

/// What the window shows of a session, its tab's title and mark, as the window last read it; it reads it again only
/// once that changed.
#[derive(Default)]
pub struct Shown(RefCell<Option<(String, AgentStatus)>>);

impl Shown {
    /// Whether `now` differs from what the window read last, which it becomes.
    pub fn moved(&self, now: (String, AgentStatus)) -> bool {
        let moved = self.0.borrow().as_ref() != Some(&now);
        if moved {
            *self.0.borrow_mut() = Some(now);
        }
        moved
    }
}

/// What the tab and the workspace's row in the sidebar show of the session in `state`: it waits for the user, works,
/// also in what runs on beside its turn, could not start or ended with an error, finished a turn while the user looked
/// elsewhere, as `unseen` tells, or rests.
pub fn mark(state: &State, unseen: bool) -> AgentStatus {
    match state.status() {
        Status::RequiresAction => AgentStatus::Waiting,
        Status::Running => AgentStatus::Running,
        Status::Idle if state.busy() || delegates(state.thread()) => AgentStatus::Running,
        Status::Idle if state.problem().is_some() => AgentStatus::Failed,
        Status::Idle if unseen => AgentStatus::Attention,
        Status::Idle => AgentStatus::Idle,
    }
}

impl Refresh {
    pub fn of(thread: &Thread, changes: &[Change]) -> Refresh {
        let mut refresh = Refresh::default();
        for change in changes {
            match change {
                Change::Cleared => {
                    return Refresh {
                        controls: true,
                        status: true,
                        plans: true,
                        overview: true,
                        sessions: true,
                        tool_ended: false,
                    };
                }
                Change::Header(field) => {
                    refresh.controls |= *field != Field::Activity;
                    refresh.status = true;
                    refresh.overview = true;
                    refresh.sessions |= *field == Field::Session;
                }
                Change::Usage => refresh.status = true,
                Change::Subagent(_) | Change::Background => refresh.overview = true,
                Change::Inserted {
                    lane: Lane::Main, id, ..
                }
                | Change::Updated { lane: Lane::Main, id } => match thread.entry(*id).map(|entry| &entry.kind) {
                    Some(EntryKind::Notice(_)) => refresh.status = true,
                    Some(EntryKind::UserMessage(_)) => {
                        refresh.status = true;
                        refresh.overview = true;
                    }
                    Some(EntryKind::PlanApproval(_)) => refresh.plans = true,
                    Some(EntryKind::ToolCall(call)) if may_change_files(call) => refresh.tool_ended = true,
                    _ => {}
                },
                Change::Removed { lane: Lane::Main, .. } => {
                    refresh.status = true;
                    refresh.plans = true;
                    refresh.overview = true;
                }
                _ => {}
            }
        }
        refresh
    }
}

/// Whether `call` ended and was of a kind that may change files.
fn may_change_files(call: &ToolCall) -> bool {
    matches!(call.status, ToolStatus::Completed | ToolStatus::Failed)
        && !matches!(
            call.kind,
            ToolKind::Read | ToolKind::Search | ToolKind::Think | ToolKind::Fetch | ToolKind::SwitchMode
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{AgentMessage, ThreadId, Update};

    #[test]
    fn streamed_text_does_not_refresh_controls_plans_status_or_the_work() {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some("m".into()),
            at: std::time::UNIX_EPOCH,
            entry: EntryKind::AgentMessage(AgentMessage {
                markdown: "hello".into(),
                streaming: true,
            }),
        });
        let changes = thread.apply(Update::Append {
            key: "m".into(),
            text: " world".into(),
        });
        let refresh = Refresh::of(&thread, &changes);
        assert!(!refresh.controls && !refresh.status && !refresh.plans && !refresh.overview);
        let refresh = Refresh::of(&thread, &[Change::Header(Field::Model)]);
        assert!(refresh.controls);
        let refresh = Refresh::of(&thread, &[Change::Header(Field::Activity)]);
        assert!(refresh.overview && !refresh.controls && !refresh.sessions);
        assert!(Refresh::of(&thread, &[Change::Header(Field::Session)]).sessions);
    }

    #[test]
    fn only_an_ended_tool_that_may_change_files_says_so() {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        let mut put = |kind: ToolKind, status: ToolStatus| {
            let mut call = ToolCall::new("toolu", "Tool", kind);
            call.status = status;
            let changes = thread.apply(Update::Put {
                lane: Lane::Main,
                key: Some("tool".into()),
                at: std::time::UNIX_EPOCH,
                entry: EntryKind::ToolCall(call),
            });
            Refresh::of(&thread, &changes).tool_ended
        };
        assert!(!put(ToolKind::Edit, ToolStatus::InProgress));
        assert!(put(ToolKind::Edit, ToolStatus::Completed));
        assert!(put(ToolKind::Execute, ToolStatus::Failed));
        assert!(!put(ToolKind::Read, ToolStatus::Completed));
    }

    #[test]
    fn usage_and_background_output_only_touch_the_status_line() {
        let thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        let refresh = Refresh::of(&thread, &[Change::Usage]);
        assert!(refresh.status && !refresh.overview && !refresh.controls);
        let refresh = Refresh::of(&thread, &[Change::BackgroundOutput]);
        assert!(!refresh.status && !refresh.overview && !refresh.controls);
        assert!(Refresh::of(&thread, &[Change::Background]).overview);
    }

    #[test]
    fn the_window_reads_a_working_session_again_only_when_its_title_or_mark_changed() {
        let shown = Shown::default();
        let asked = (0..10_000)
            .filter(|_| shown.moved(("Fix the build".into(), AgentStatus::Running)))
            .count();
        assert_eq!(asked, 1);
        assert!(shown.moved(("Fix the build".into(), AgentStatus::Waiting)));
        assert!(shown.moved(("Fix the tests".into(), AgentStatus::Waiting)));
        assert!(!shown.moved(("Fix the tests".into(), AgentStatus::Waiting)));
    }

    #[test]
    fn a_session_waits_while_it_requires_action_and_works_while_its_turn_runs() {
        let state = |status| {
            let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
            thread.apply(Update::Status(status));
            let choice = crate::AgentChoice::default();
            let idle = std::sync::Arc::new(Thread::new(ThreadId::from("t"), "test", "/tmp"));
            let mut state = State::new(&crate::Agent::Claude, crate::source::Source::Idle, idle, choice);
            state.absorbed(std::sync::Arc::new(thread));
            state
        };
        assert_eq!(mark(&state(Status::RequiresAction), true), AgentStatus::Waiting);
        assert_eq!(mark(&state(Status::Running), true), AgentStatus::Running);
        assert_eq!(mark(&state(Status::Idle), false), AgentStatus::Idle);
    }

    #[test]
    fn a_resting_session_shows_its_problem_before_the_turn_the_user_has_not_seen() {
        use crate::source::{Problem, Source};
        let thread = std::sync::Arc::new(Thread::new(ThreadId::from("t"), "test", "/tmp"));
        let choice = crate::AgentChoice::default();
        let mut state = State::new(&crate::Agent::Claude, Source::Idle, thread, choice);
        assert_eq!(mark(&state, false), AgentStatus::Idle);
        assert_eq!(mark(&state, true), AgentStatus::Attention);
        state.set_problem(Some(Problem::NotFound));
        assert_eq!(mark(&state, true), AgentStatus::Failed);
        state.set_compact_asked(true);
        assert_eq!(mark(&state, true), AgentStatus::Running, "it works on what was asked");
    }
}
