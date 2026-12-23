//! The terminals the iPhone names and their last lines (E253).

use ide_companion::{TERMINAL_LINES, TextTail};
use ide_ui_common::workspace_host::{TabId, Workspace};
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use splat_i18n::t;

use crate::host::{sidebar_host, terminals_host};
use crate::snapshot::workspace_id;
use crate::state::State;

/// How many bytes of the terminal's lines the Mac reads at most.
const TAIL_BYTES: usize = 256 * 1024;

pub(crate) fn gone() -> &'static str {
    t("Das Terminal ist auf dem Mac nicht mehr offen.")
}

/// The workspace, the tab and the title of the terminal the iPhone knows as `session`.
pub(crate) fn find(cx: &State, prefix: &str, session: &str) -> Option<(Workspace, TabId, String)> {
    sidebar_host().workspaces().into_iter().find_map(|workspace| {
        let id = workspace_id(cx, prefix, workspace);
        let terminal = terminals_host()
            .terminals(workspace)
            .into_iter()
            .find(|t| format!("{id}-{}", t.tab.get()) == session)?;
        Some((workspace, terminal.tab, terminal.title))
    })
}

/// The view of terminal `tab`, its shell started if the workspace restored it and it never showed.
pub(crate) fn live(workspace: Workspace, tab: TabId) -> Option<Retained<TerminalView>> {
    terminals_host().terminal_view(workspace, tab)
}

/// The last lines of terminal `session`, masked, with what it runs; `None` when it is no longer open.
pub(crate) fn read_tail(cx: &State, prefix: &str, session: &str) -> Option<TextTail> {
    let (workspace, tab, title) = find(cx, prefix, session)?;
    let view = live(workspace, tab)?;
    let mut lines = view.with_session(|s| s.tail_rows(TERMINAL_LINES, TAIL_BYTES))?;
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    ide_core::redact::redact_lines(&mut lines);
    let mut tail = TextTail::of(&title, lines, TERMINAL_LINES);
    tail.running = running_of(workspace, tab);
    Some(tail)
}

/// The program terminal `tab` runs in place of a waiting shell, as the iPhone is shown it.
pub(crate) fn running_of(workspace: Workspace, tab: TabId) -> Option<String> {
    terminals_host()
        .running(workspace, tab)
        .map(|running| ide_core::redact::redact(&running).into_owned())
}
