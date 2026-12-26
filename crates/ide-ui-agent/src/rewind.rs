//! Rewinding the conversation to just before a prompt (I6): the agent resumes the session as a new branch that ends
//! there, guarded so that it refuses rather than drops more than that prompt's turn.

use std::sync::Arc;
use std::time::SystemTime;

use ide_thread::{
    Change, Entry, EntryId, EntryKind, IndexEntry, Lane, Notice, Subagent, SubagentPatch, TaskStatus, Thread, Update,
};
use ide_ui_common::workspace_host::Notices;
use splat_i18n::{t, tf};

use super::tab::AgentTab;

pub(crate) use ide_ui_agent_model::fork::Fork;

/// The code is back as it was before user message `id`: the conversation follows, unless the agent works again.
pub(crate) fn code_is_back(tab: &AgentTab, id: u64) {
    if !tab.state.borrow().busy() {
        rewind_conversation(tab, id);
    }
}

/// `thread` up to, not including, the main-lane entry `prompt`, with the agent's ids of each kept entry, so that a
/// later rewind to an earlier prompt still finds them. Subagents keep their own timelines; those that still ran
/// stop with the process the rewind ends.
pub(crate) fn kept_before(thread: &Thread, prompt: EntryId) -> Thread {
    let main = thread.entries(&Lane::Main);
    kept_until(thread, main.iter().position(|e| e.id == prompt).unwrap_or(main.len()))
}

/// `thread` with the first `cut` entries of its main lane.
fn kept_until(thread: &Thread, cut: usize) -> Thread {
    let mut kept = Thread::new(thread.id().clone(), thread.agent(), thread.cwd());
    if !thread.title().is_empty() {
        kept.apply(Update::Title(thread.title().to_string()));
    }
    let main = thread.entries(&Lane::Main);
    let mut updates = Vec::new();
    for (n, entry) in main[..cut].iter().enumerate() {
        let key = format!("kept:{n}");
        updates.push(Update::Put {
            lane: Lane::Main,
            key: Some(key.clone()),
            at: entry.at,
            entry: entry.kind.clone(),
        });
        if let Some(uuid) = &entry.uuid {
            updates.push(Update::Chain {
                key,
                uuid: uuid.clone(),
                follows: entry.follows.clone(),
            });
        }
        if let EntryKind::ToolCall(call) = &entry.kind
            && let Some(sub) = thread.subagent(&call.call_id)
        {
            updates.push(Update::Subagent(patch_of(sub)));
            let lane = Lane::Subagent(sub.key.clone());
            for (m, inner) in thread.entries(&lane).iter().enumerate() {
                updates.push(Update::Put {
                    lane: lane.clone(),
                    key: Some(format!("kept:{n}:{m}")),
                    at: inner.at,
                    entry: inner.kind.clone(),
                });
            }
        }
    }
    kept.apply_all(updates);
    kept
}

/// Whether the conversation can go back to just before the prompt `entry`: a later prompt of a session the agent
/// knows, or the first prompt, before which a new session starts.
pub(crate) fn conversation_rewindable(tab: &AgentTab, entry: &Entry) -> bool {
    let state = tab.state.borrow();
    let thread = state.thread();
    let first = first_prompt(thread) == Some(entry.id);
    let known = thread.session().is_some() || state.resume().is_some();
    first || (known && thread.rewind_before(entry.id).is_some())
}

/// Ends the session and starts it again as a branch that stops just before the prompt `id`, whose text goes back
/// into the composer to be sent again or changed.
pub(crate) fn rewind_conversation(tab: &AgentTab, id: u64) {
    let thread = tab.snapshot();
    let Some(entry) = thread.entries(&Lane::Main).iter().find(|e| e.id.get() == id).cloned() else {
        return;
    };
    if !matches!(entry.kind, EntryKind::UserMessage(_)) || !crate::rewind::conversation_rewindable(tab, &entry) {
        return;
    }
    if tab.state.borrow().is_reverting() {
        return;
    }
    // Codex and OpenCode cut their stored thread themselves, before the session resumes it.
    if let Some(point) = thread.rewind_before(entry.id)
        && crate::rewind::revert_in_agent(tab, &point.drops_turn, id)
    {
        return;
    }
    crate::rewind::cut_conversation(tab, &thread, &entry, true);
}

/// Asks Codex or OpenCode to drop the turn `turn` and every later one from its stored thread, then cuts the
/// conversation before prompt `id`; false for an agent that keeps no such thread.
pub(crate) fn revert_in_agent(tab: &AgentTab, turn: &str, id: u64) -> bool {
    let bound = dispatch2::MainThreadBound::new(tab.identity.weak(), tab.mtm);
    let then = move |result: Result<(), ide_core::explain::Explained>| {
        ide_ui_common::util::main_soon(move || {
            let Some(mtm) = objc2::MainThreadMarker::new() else {
                return;
            };
            let Some(tab) = bound.into_inner(mtm).upgrade() else {
                return;
            };
            match result {
                Ok(()) => {
                    let thread = tab.snapshot();
                    let entry = thread.entries(&Lane::Main).iter().find(|e| e.id.get() == id).cloned();
                    tab.state.borrow_mut().set_reverting(false);
                    if let Some(entry) = entry {
                        crate::rewind::cut_conversation(&tab, &thread, &entry, false);
                    }
                }
                Err(why) => {
                    tab.state.borrow_mut().set_reverting(false);
                    ide_ui_common::diag::report("rewinding the agent's thread", &why.0);
                    let said = format!("{}: {}", t("Zurückspulen fehlgeschlagen"), why.0);
                    tab.place.workspace().show_notice(&said);
                    crate::sending::send_queued(&tab);
                }
            }
        });
    };
    let handle = tab.state.borrow().source().handle();
    // A message sent meanwhile waits, as the session that starts after the cut would not know its turn.
    tab.state.borrow_mut().set_reverting(true);
    let reverts = handle.is_some_and(|handle| handle.revert(turn, then));
    if !reverts {
        tab.state.borrow_mut().set_reverting(false);
    }
    reverts
}

/// Ends the session and starts it again as a branch before the prompt `entry` of `thread`; the history keeps the
/// session as it was when `intact`, which a session the agent reverted is not.
pub(crate) fn cut_conversation(tab: &AgentTab, thread: &Thread, entry: &Entry, intact: bool) {
    let EntryKind::UserMessage(message) = &entry.kind else {
        return;
    };
    let session = thread
        .session()
        .map(str::to_string)
        .or_else(|| tab.state.borrow().resume().map(|r| r.session.clone()))
        .unwrap_or_default();
    let rewind = thread.rewind_before(entry.id);
    let kept = kept_before(thread, entry.id);
    let kept_entry = intact.then(|| crate::rewind::keep_in_history(tab, &session)).flatten();
    let replaying = {
        let mut state = tab.state.borrow_mut();
        let old = state.end();
        let replaying = old.is_replay();
        old.end();
        // As the session ended it, so a refused rewind brings back no work that still runs.
        let before = Thread::clone(state.thread());
        state.rewound(
            kept.clone(),
            Fork {
                session,
                rewind,
                before,
                prompted: false,
                kept_entry,
            },
        );
        replaying
    };
    forget_entries(tab);
    tab.conversation().apply(Arc::new(kept), &[Change::Cleared]);
    crate::sending::give_back(tab, message);
    tab.refresh();
    if !replaying {
        tab.launcher.start(tab);
    }
    tab.focus_composer();
}

/// Lets go of what the views of `tab` keep by the numbers of entries, which another thread gives to other entries: its
/// plan documents, the comments on plans, what was typed into cards and the cards opened.
fn forget_entries(tab: &AgentTab) {
    if let (Some(state), Some(controller)) = (tab.agents(), tab.controller()) {
        crate::plan::close_comment(&state);
        crate::plan_docs::doc::close_all(&state.plan.docs, &controller, tab.key);
    }
    tab.conversation().forget_entries();
}

/// The agent refused the rewind: the whole conversation comes back, the session resumes without the rewind, and
/// the prompt that met the refusal goes out again. The same rewind would fail again, so it is not retried.
pub(crate) fn rewind_refused(tab: &AgentTab, why: &str) {
    let (fork, message) = { tab.state.borrow_mut().take_refused_rewind() };
    let Some(fork) = fork else { return };
    if let Some(id) = &fork.kept_entry
        && let Some(agents) = tab.agents()
    {
        crate::agent_panel::remove(&agents, id);
    }
    let mut before = fork.before;
    before.apply(Update::Put {
        lane: Lane::Main,
        key: None,
        at: SystemTime::now(),
        entry: EntryKind::Notice(Notice::RewindRejected {
            detail: why.to_string(),
        }),
    });
    {
        let mut state = tab.state.borrow_mut();
        let old = state.end();
        old.end();
        state.rewind_undone(before.clone(), message);
    }
    forget_entries(tab);
    tab.conversation().apply(Arc::new(before), &[Change::Cleared]);
    tab.refresh_queue();
    tab.refresh();
    tab.launcher.start(tab);
}

/// Lists the session `session` as it stands before a rewind as a history entry of its own, which reopening
/// resumes; the tab goes on with the branch.
pub(crate) fn keep_in_history(tab: &AgentTab, session: &str) -> Option<ide_thread::ThreadId> {
    if session.is_empty() {
        return None;
    }
    let agents = tab.agents()?;
    let id = ide_thread::ThreadId::new();
    let entry = IndexEntry {
        id: id.clone(),
        title: tf("{} · vor dem Zurückspulen", &[&tab.title()]),
        agent: tab.identity.agent().id().to_string(),
        group: None,
        archived: false,
        last_activity: SystemTime::now(),
        status: ide_thread::Status::Idle,
        session: Some(session.to_string()),
        cwd: Some(tab.cwd().to_path_buf()),
        cost_usd: tab.snapshot().usage().billed_cost(),
    };
    crate::agent_panel::upsert(&agents, entry);
    Some(id)
}

fn first_prompt(thread: &Thread) -> Option<EntryId> {
    thread
        .entries(&Lane::Main)
        .iter()
        .find(|e| matches!(e.kind, EntryKind::UserMessage(_)))
        .map(|e| e.id)
}

fn patch_of(sub: &Subagent) -> SubagentPatch {
    let status = if sub.status.is_final() {
        sub.status
    } else {
        TaskStatus::Stopped
    };
    SubagentPatch {
        task_id: sub.task_id.clone(),
        agent_type: sub.agent_type.clone(),
        description: Some(sub.description.clone()),
        status: Some(status),
        ended: sub.ended,
        elapsed: Some(sub.elapsed),
        tokens: Some(sub.tokens),
        tool_uses: Some(sub.tool_uses),
        last_tool: sub.last_tool.clone(),
        summary: sub.summary.clone(),
        cancellable: Some(false),
        backgrounded: Some(sub.backgrounded),
        parent: sub.parent.clone(),
        ..SubagentPatch::new(sub.key.clone(), sub.started)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use ide_claude::replay::Replay;
    use ide_thread::ThreadId;

    use super::*;

    const QUESTION: &str = include_str!("../../ide-claude/tests/fixtures/recorded_question.ndjson");
    const SUBAGENT: &str = include_str!("../../ide-claude/tests/fixtures/recorded_subagent_background.ndjson");

    fn replayed(recording: &str) -> Thread {
        let thread = Thread::new(ThreadId::from("t"), "claude", "/tmp/x");
        let mut replay = Replay::new(thread, UNIX_EPOCH + Duration::from_secs(1), Duration::from_millis(10));
        replay.feed_all(recording);
        replay.into_thread()
    }

    fn prompts(thread: &Thread) -> Vec<EntryId> {
        thread
            .entries(&Lane::Main)
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::UserMessage(_)))
            .map(|e| e.id)
            .collect()
    }

    #[test]
    fn a_rewind_keeps_the_turns_before_the_prompt_with_their_ids() {
        let thread = replayed(QUESTION);
        let second = prompts(&thread)[1];
        let kept = kept_before(&thread, second);
        let main = thread.entries(&Lane::Main);
        let cut = main.iter().position(|e| e.id == second).unwrap();
        assert_eq!(kept.entries(&Lane::Main).len(), cut);
        for (old, new) in main[..cut].iter().zip(kept.entries(&Lane::Main)) {
            assert_eq!((&old.uuid, &old.kind), (&new.uuid, &new.kind));
        }
        let rewind = thread
            .rewind_before(second)
            .expect("the second prompt can be rewound to");
        let last = kept.entries(&Lane::Main).iter().rev().find_map(|e| e.uuid.clone());
        assert_eq!(
            last.as_deref(),
            Some(rewind.fork_at.as_str()),
            "the kept turn ends where the fork starts"
        );
    }

    #[test]
    fn a_subagent_keeps_its_timeline_and_stops_with_the_process() {
        let lines: Vec<&str> = SUBAGENT.lines().take(174).collect();
        let thread = replayed(&lines.join("\n"));
        let all = kept_until(&thread, thread.entries(&Lane::Main).len());
        let sub = thread.subagents().first().expect("the recording starts a subagent");
        assert_eq!(sub.status, TaskStatus::Running);
        let kept_sub = all.subagent(&sub.key).expect("the subagent is kept");
        assert_eq!(kept_sub.status, TaskStatus::Stopped);
        assert_eq!(
            all.entries(&Lane::Subagent(sub.key.clone())).len(),
            thread.entries(&Lane::Subagent(sub.key.clone())).len()
        );
    }
}
