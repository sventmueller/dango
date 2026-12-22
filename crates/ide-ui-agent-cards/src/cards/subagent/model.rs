//! What a subagent's card shows of it, without the views.

use std::time::Duration;

use ide_thread::{Entry, EntryKind, Lane, Subagent, TaskStatus, Thread, ToolView};

/// How many entries of a subagent's timeline an open card shows, the latest.
const SHOWN_ENTRIES: usize = 40;
/// How deep subagents started by subagents are searched for requests.
const NESTING: usize = 8;

/// Whether the card offers to stop the subagent: it runs, the agent named its task and lets it stop on its own.
pub(crate) fn stoppable(sub: &Subagent) -> bool {
    sub.status == TaskStatus::Running && sub.task_id.is_some() && sub.cancellable
}

/// How long the subagent has run: while it runs at least the time since it started, else what the agent reported.
pub(crate) fn running_time(sub: &Subagent, since_start: Duration) -> Duration {
    if sub.status == TaskStatus::Running {
        since_start.max(sub.elapsed)
    } else {
        sub.elapsed
    }
}

/// The summary of its progress, which shows only while it runs.
pub(crate) fn progress(sub: &Subagent) -> Option<&str> {
    sub.summary.as_deref().filter(|_| sub.status == TaskStatus::Running)
}

/// The report the card ends with: the summary of a subagent that ended, else its own report in the tool's output,
/// which `output` reads only then.
pub(crate) fn report(sub: Option<&Subagent>, output: impl FnOnce() -> Option<String>) -> Option<String> {
    let finished = sub.filter(|s| s.status.is_final()).and_then(|s| s.summary.clone());
    finished.or_else(|| output().map(|o| report_of(&o)))
}

/// How many of `count` entries an open card leaves out before the latest it shows.
pub(crate) fn skipped(count: usize) -> usize {
    count.saturating_sub(SHOWN_ENTRIES)
}

/// The requests in `lane` and in the timelines of the subagents it started that wait for the user, in order; a folded
/// card shows them so they can be answered without opening it.
pub(crate) fn waiting<'a>(thread: &'a Thread, lane: &Lane) -> Vec<&'a Entry> {
    let mut out = Vec::new();
    collect_waiting(thread, lane, 0, &mut out);
    out
}

fn collect_waiting<'a>(thread: &'a Thread, lane: &Lane, depth: usize, out: &mut Vec<&'a Entry>) {
    for entry in thread.entries(lane) {
        if entry.kind.waits_for_answer() {
            out.push(entry);
        }
        if depth < NESTING
            && let EntryKind::ToolCall(call) = &entry.kind
            && matches!(call.view, ToolView::Agent { .. })
        {
            collect_waiting(thread, &Lane::Subagent(call.call_id.clone()), depth + 1, out);
        }
    }
}

/// The subagent's own report in a tool result, without the frame the CLI wraps it in for the model.
pub(crate) fn report_of(output: &str) -> String {
    let body = output
        .find("The report follows:")
        .map_or(output, |at| &output[at + "The report follows:".len()..]);
    let body = body.split("agentId:").next().unwrap_or(body);
    body.split("<usage>").next().unwrap_or(body).trim().to_string()
}

#[cfg(test)]
mod tests;
