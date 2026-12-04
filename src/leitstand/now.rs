//! The last steps of the session that works on an order, for the order's tab (E223).

use std::path::Path;

use ide_factory::OrderId;
use ide_thread::{EntryKind, Lane, Thread, ToolCall, ToolKind, ToolView};
use ide_ui_factory::model::detail::{NowStep, STEPS};

use super::Leitstand;

/// The step `call` takes, by what its card shows.
fn step(call: &ToolCall) -> NowStep {
    match &call.view {
        ToolView::Read { path, .. } => NowStep::Reads(path.clone()),
        ToolView::Edit { path, .. } | ToolView::Write { path, .. } => NowStep::Edits(path.clone()),
        ToolView::Command { command, .. } => NowStep::Runs(first_line(command)),
        ToolView::Search { pattern, .. } => NowStep::Searches(pattern.clone()),
        ToolView::WebSearch { query } => NowStep::Searches(query.clone()),
        _ => by_kind(call),
    }
}

/// The step of a call whose card has no view of its own, from its kind and the path its input names.
fn by_kind(call: &ToolCall) -> NowStep {
    let path = ["file_path", "path"]
        .iter()
        .find_map(|key| call.input.get(*key).and_then(|v| v.as_str()))
        .map(str::to_string);
    match (call.kind, path) {
        (ToolKind::Edit, Some(path)) => NowStep::Edits(path),
        (ToolKind::Read, Some(path)) => NowStep::Reads(path),
        _ => NowStep::Other(call.title.clone()),
    }
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    if line.chars().count() > 80 {
        format!("{}…", line.chars().take(79).collect::<String>())
    } else {
        line.to_string()
    }
}

/// The last `STEPS` tool calls of the thread's main timeline, oldest first.
pub(super) fn steps(thread: &Thread) -> Vec<NowStep> {
    let mut steps: Vec<NowStep> = thread
        .entries(&Lane::Main)
        .iter()
        .rev()
        .filter_map(|entry| match &entry.kind {
            EntryKind::ToolCall(call) => Some(step(call)),
            _ => None,
        })
        .take(STEPS)
        .collect();
    steps.reverse();
    steps
}

/// `step` with a path inside `worktree` shown relative to it.
fn relative(step: NowStep, worktree: Option<&Path>) -> NowStep {
    let short = |path: String| {
        worktree
            .and_then(|tree| Path::new(&path).strip_prefix(tree).ok())
            .map_or(path.clone(), |rest| rest.to_string_lossy().into_owned())
    };
    match step {
        NowStep::Reads(path) => NowStep::Reads(short(path)),
        NowStep::Edits(path) => NowStep::Edits(short(path)),
        other => other,
    }
}

/// The last steps of the session that works on `order` of `root`, oldest first; none while no session works.
pub(super) fn now_steps(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Vec<NowStep> {
    let steps = leitstand
        .sessions
        .borrow()
        .links
        .values()
        .find(|link| link.root == root && link.order == *order)
        .map(|link| link.now.clone())
        .unwrap_or_default();
    let worktree = leitstand.worktree(root, order);
    steps
        .into_iter()
        .map(|step| relative(step, worktree.as_deref()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_the_worktree_reads_relative_to_it() {
        let tree = Path::new("/tmp/wt");
        assert_eq!(
            relative(NowStep::Edits("/tmp/wt/src/a.rs".into()), Some(tree)),
            NowStep::Edits("src/a.rs".into())
        );
        assert_eq!(
            relative(NowStep::Reads("/etc/hosts".into()), Some(tree)),
            NowStep::Reads("/etc/hosts".into())
        );
        assert_eq!(first_line("cargo test\nmore"), "cargo test");
    }

    #[test]
    fn a_call_without_a_view_counts_by_its_kind_and_path() {
        let mut write = ToolCall::new("t1", "Write", ToolKind::Edit);
        write.input = serde_json::json!({"file_path": "/tmp/wt/notes.txt", "content": "notes"});
        assert_eq!(step(&write), NowStep::Edits("/tmp/wt/notes.txt".into()));
        let think = ToolCall::new("t2", "Plan", ToolKind::Think);
        assert_eq!(step(&think), NowStep::Other(think.title.clone()));
    }
}
