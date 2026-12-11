//! A terminal's last lines for the iPhone, stopping what it runs (E253), and a line typed into it or a new terminal
//! that runs a command (E259).

use ide_companion::{Detail, TERMINAL_LINES, TextTail};
use ide_core::explain::Explained;
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use splat_i18n::t;

use super::answer::Answer;
use ide_ui_common::workspace_host::{TabId, Workspace};

use super::commands::{find_workspace, no_workspace, not_trusted, runs};
use crate::snapshot::workspace_id;
use crate::{State, host};

/// How many bytes of the terminal's lines the Mac reads at most.
const TAIL_BYTES: usize = 256 * 1024;

fn gone() -> &'static str {
    t("Das Terminal ist auf dem Mac nicht mehr offen.")
}

/// The workspace, the tab and the title of the terminal the iPhone knows as `session`.
pub(super) fn find(cx: &State, prefix: &str, session: &str) -> Option<(Workspace, TabId, String)> {
    host().workspaces().into_iter().find_map(|workspace| {
        let id = workspace_id(cx, prefix, workspace);
        let terminal = host()
            .terminals(workspace)
            .into_iter()
            .find(|t| format!("{id}-{}", t.tab.get()) == session)?;
        Some((workspace, terminal.tab, terminal.title))
    })
}

/// The view of terminal `tab`, its shell started if the workspace restored it and it never showed (F15).
fn live(workspace: Workspace, tab: TabId) -> Option<Retained<TerminalView>> {
    host().terminal_view(workspace, tab)
}

/// Answers with the last lines of terminal `session` and has the Mac keep them in its live record for a while, which
/// the iPhone reads while its screen shows (E269).
pub(super) fn tail(cx: &State, prefix: &str, session: &str, answer: Answer) {
    let Some(tail) = read_tail(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    super::live::watch(cx, session);
    answer.detail(Ok(Detail::Text(tail)));
}

/// The last lines of terminal `session`, masked, with what it runs; `None` when it is no longer open.
pub(super) fn read_tail(cx: &State, prefix: &str, session: &str) -> Option<TextTail> {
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

pub(super) fn interrupt(cx: &State, prefix: &str, session: &str, answer: Answer) {
    let Some((workspace, tab, _)) = find(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    let sent = live(workspace, tab).and_then(|view| view.with_session(|s| s.type_bytes(vec![0x03])));
    answer.done(sent.ok_or_else(|| Explained(gone().to_owned())));
}

/// The program terminal `tab` runs in place of a waiting shell, as the iPhone is shown it.
fn running_of(workspace: Workspace, tab: TabId) -> Option<String> {
    host()
        .running(workspace, tab)
        .map(|running| ide_core::redact::redact(&running).into_owned())
}

/// Why line `text` may not be typed into a terminal running `now` when the iPhone saw it run `seen`, if it may not.
fn refusal(text: &str, seen: Option<&str>, now: Option<&str>) -> Option<&'static str> {
    if text.chars().any(|c| c.is_control() && c != '\t') {
        return Some(t("Die Zeile darf keine Zeilenumbrüche oder Steuerzeichen enthalten."));
    }
    match (seen, now) {
        (None, None) => None,
        (None, Some(_)) => Some(t("Im Terminal läuft gerade ein Befehl.")),
        (Some(_), None) => Some(t("Der Befehl ist inzwischen beendet.")),
        (Some(seen), Some(now)) if seen != now => Some(t("Im Terminal läuft inzwischen ein anderer Befehl.")),
        (Some(_), Some(_)) => None,
    }
}

/// Types `text` and Enter into terminal `session`: a command for its waiting shell, or an answer to the program the
/// iPhone saw running there.
pub(super) fn type_line(cx: &State, prefix: &str, session: &str, text: &str, seen: Option<&str>, answer: Answer) {
    let Some((workspace, tab, _)) = find(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    if !runs(workspace) {
        return answer.refuse(not_trusted());
    }
    if let Some(why) = refusal(text, seen, running_of(workspace, tab).as_deref()) {
        return answer.refuse(why);
    }
    let line = format!("{text}\r").into_bytes();
    let sent = live(workspace, tab).and_then(|view| view.with_session(|s| s.type_bytes(line)));
    answer.done(sent.ok_or_else(|| Explained(gone().to_owned())));
}

/// Opens a terminal in workspace `workspace` that runs `command` if there is one; the answer names it.
pub(super) fn open(cx: &State, prefix: &str, workspace: &str, command: Option<&str>, answer: Answer) {
    let Some(workspace) = find_workspace(cx, prefix, workspace) else {
        return answer.refuse(no_workspace());
    };
    if !runs(workspace) {
        return answer.refuse(not_trusted());
    }
    if let Some(why) = command.and_then(|command| refusal(command, None, None)) {
        return answer.refuse(why);
    }
    let Some(cwd) = workspace.project_root().filter(|dir| dir.is_dir()) else {
        return answer.refuse(no_workspace());
    };
    let Some(tab) = host().open_terminal(workspace, &cwd, command.map(str::to_owned)) else {
        return answer.refuse(gone());
    };
    let mut tail = TextTail::of(t("Terminal"), Vec::new(), TERMINAL_LINES);
    tail.session = Some(format!("{}-{}", workspace_id(cx, prefix, workspace), tab.get()));
    tail.running = command.map(|command| ide_core::redact::redact(command).into_owned());
    answer.detail(Ok(Detail::Text(tail)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_only_where_the_iphone_saw_it_go() {
        assert_eq!(refusal("ls", None, None), None);
        assert_eq!(refusal("y", Some("apt install"), Some("apt install")), None);
        assert!(refusal("ls", None, Some("vim")).is_some());
        assert!(refusal("y", Some("apt install"), None).is_some());
        assert!(refusal("y", Some("apt install"), Some("rm -i x")).is_some());
        assert!(refusal("ls\nrm -rf /", None, None).is_some());
        assert!(refusal("a\u{1b}[A", None, None).is_some());
        assert_eq!(refusal("a\tb", None, None), None);
    }
}
