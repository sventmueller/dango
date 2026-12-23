//! What a tab does with news of its session: [`take_in`] puts the new thread into the tab's state and says what
//! follows from it, as steps in the order the tab carries them out.

use std::sync::Arc;

use ide_agent_host::finish::delegates;
use ide_thread::{Change, Status, Thread};

use crate::model::State;
use crate::refresh::Refresh;

/// One thing a tab does after news of its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The session works, so the time after which a tab out of view releases it starts anew.
    StayAwake,
    /// Keeps the settings the session confirmed for the agent's next sessions.
    KeepConfirmed,
    /// Puts the user's last picks on the session where it has not taken them yet.
    ApplyPicks,
    /// Shows the thread's entries in the timeline.
    ShowEntries,
    /// Shows the thread's state around the timeline.
    ShowState(Reach),
    ShowPlans,
    /// Tells the app that a tool ended which may have changed files.
    ToolEnded,
    /// Has Plan+ answer the requests it allows.
    AnswerPlanPlus,
    /// Reacts to the new status; the end of a turn sends the next queued prompt.
    StatusMoved {
        before: Status,
        now: Status,
    },
    /// Shows the tab's mark in the tab bar.
    ShowMark,
    /// Watches for the end of all work, delegated work included.
    WorkMoved {
        before: bool,
        now: bool,
        delegating: bool,
    },
    ShowQueue,
    SendQueued,
    /// Records the session in the thread index.
    Persist,
    /// Advances the running times every second.
    Tick,
    /// Shows the session's subagents and background work, in the Agents panel too where its `sessions` changed.
    ShowWork {
        sessions: bool,
    },
    /// Tells the app that the thread changed.
    ThreadChanged,
}

/// How much of what stands around the timeline is shown anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The head, the composer, the status line and the overlays.
    All,
    /// All of it if the timeline got its first row or lost its last one, which only the timeline knows once it shows
    /// the entries; else the status line where `status`.
    IfRowsAppeared { status: bool },
}

/// What the steps compare between the thread before and after the news.
struct Seen {
    status: Status,
    busy: bool,
    compacting: bool,
    delegates: bool,
}

impl Seen {
    fn of(state: &State) -> Seen {
        Seen {
            status: state.status(),
            busy: state.busy(),
            compacting: state.compacting(),
            delegates: delegates(state.thread()),
        }
    }
}

/// Takes `thread`, which `changes` led to, into `state` and says what the tab does then, in order; `acp` says whether
/// the tab runs an ACP agent, which takes the user's last picks only while it rests.
pub fn take_in(state: &mut State, thread: Arc<Thread>, changes: &[Change], acp: bool) -> Vec<Step> {
    let refresh = Refresh::of(&thread, changes);
    let before = Seen::of(state);
    let title_changed = thread.title() != state.thread().title();
    let background = thread.background().iter().any(|task| !task.status.is_final());
    state.absorbed(thread);
    let now = Seen::of(state);
    let moved = before.status != now.status;

    let mut steps = Vec::new();
    let mut when = |holds: bool, step: Step| {
        if holds {
            steps.push(step);
        }
    };
    when(now.status != Status::Idle || background, Step::StayAwake);
    when(true, Step::KeepConfirmed);
    when(moved && now.status == Status::Idle && acp, Step::ApplyPicks);
    when(true, Step::ShowEntries);
    let all = refresh.controls || changes.is_empty() || title_changed || moved || before.busy != now.busy;
    let status = refresh.status;
    let reach = if all {
        Reach::All
    } else {
        Reach::IfRowsAppeared { status }
    };
    when(true, Step::ShowState(reach));
    when(refresh.plans, Step::ShowPlans);
    when(refresh.tool_ended, Step::ToolEnded);
    when(true, Step::AnswerPlanPlus);
    let (from, to) = (before.status, now.status);
    when(moved, Step::StatusMoved { before: from, now: to });
    when(before.delegates != now.delegates, Step::ShowMark);
    when(
        true,
        Step::WorkMoved {
            before: before.busy || before.delegates,
            now: now.busy || now.delegates,
            delegating: now.delegates,
        },
    );
    when(before.compacting != now.compacting, Step::ShowQueue);
    // A compaction outside a turn ends without a status of its own, which would leave the queue waiting.
    when(!moved && before.busy && !now.busy, Step::SendQueued);
    when(title_changed || moved, Step::Persist);
    when(now.status != Status::Idle, Step::Tick);
    let sessions = refresh.sessions;
    when(refresh.overview, Step::ShowWork { sessions });
    when(true, Step::ThreadChanged);
    steps
}

#[cfg(test)]
mod tests;
