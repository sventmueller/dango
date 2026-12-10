//! A terminal's last lines for the iPhone, stopping what it runs (E253), and a line typed into it or a new terminal
//! that runs a command (E259).

use ide_companion::{Detail, TERMINAL_LINES, TextTail};
use ide_core::explain::Explained;
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use splat_i18n::t;

use super::answer::Answer;
use super::commands::{find_controller, no_workspace, not_trusted};
use crate::context::AppContext;
use crate::window::workspaces::{terminal_of, workspace_id};
use crate::window::{TabId, WindowController};

/// How many bytes of the terminal's lines the Mac reads at most.
const TAIL_BYTES: usize = 256 * 1024;

fn gone() -> &'static str {
    t("Das Terminal ist auf dem Mac nicht mehr offen.")
}

/// The window, the tab and the title of the terminal the iPhone knows as `session`.
fn find(cx: &AppContext, prefix: &str, session: &str) -> Option<(Retained<WindowController>, TabId, String)> {
    cx.windows()
        .all()
        .into_iter()
        .filter(|c| !c.is_closed())
        .find_map(|controller| {
            let (tab, title) = terminal_of(prefix, &controller, session)?;
            Some((controller, tab, title))
        })
}

/// The view of terminal `tab`, its shell started if the window restored it and it never showed (F15).
fn live(controller: &WindowController, tab: TabId) -> Option<Retained<TerminalView>> {
    let view = crate::terminal::of_document(controller, tab)?;
    if controller.is_trusted() {
        crate::terminal::wake(&view);
    }
    Some(view)
}

pub(super) fn tail(cx: &AppContext, prefix: &str, session: &str, answer: Answer) {
    let Some((controller, tab, title)) = find(cx, prefix, session) else {
        return answer.refuse(cx, gone());
    };
    let Some(view) = live(&controller, tab) else {
        return answer.refuse(cx, gone());
    };
    let Some(mut lines) = view.with_session(|s| s.tail_rows(TERMINAL_LINES, TAIL_BYTES)) else {
        return answer.refuse(cx, gone());
    };
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    ide_core::redact::redact_lines(&mut lines);
    let mut tail = TextTail::of(&title, lines, TERMINAL_LINES);
    tail.running = running_of(cx, tab);
    answer.detail(cx, Ok(Detail::Text(tail)));
}

pub(super) fn interrupt(cx: &AppContext, prefix: &str, session: &str, answer: Answer) {
    let Some((controller, tab, _)) = find(cx, prefix, session) else {
        return answer.refuse(cx, gone());
    };
    let sent = live(&controller, tab).and_then(|view| view.with_session(|s| s.type_bytes(vec![0x03])));
    answer.done(cx, sent.ok_or_else(|| Explained(gone().to_owned())));
}

/// The program terminal `tab` runs in place of a waiting shell, as the iPhone is shown it.
fn running_of(cx: &AppContext, tab: TabId) -> Option<String> {
    cx.terminals()
        .shell_of_tab(tab)
        .and_then(|(running, _, _)| running)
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
pub(super) fn type_line(cx: &AppContext, prefix: &str, session: &str, text: &str, seen: Option<&str>, answer: Answer) {
    let Some((controller, tab, _)) = find(cx, prefix, session) else {
        return answer.refuse(cx, gone());
    };
    if !controller.is_trusted() {
        return answer.refuse(cx, not_trusted());
    }
    if let Some(why) = refusal(text, seen, running_of(cx, tab).as_deref()) {
        return answer.refuse(cx, why);
    }
    let line = format!("{text}\r").into_bytes();
    let sent = live(&controller, tab).and_then(|view| view.with_session(|s| s.type_bytes(line)));
    answer.done(cx, sent.ok_or_else(|| Explained(gone().to_owned())));
}

/// Opens a terminal in workspace `workspace` that runs `command` if there is one; the answer names it.
pub(super) fn open(cx: &AppContext, prefix: &str, workspace: &str, command: Option<&str>, answer: Answer) {
    let Some(controller) = find_controller(cx, prefix, workspace) else {
        return answer.refuse(cx, no_workspace());
    };
    if !controller.is_trusted() {
        return answer.refuse(cx, not_trusted());
    }
    if let Some(why) = command.and_then(|command| refusal(command, None, None)) {
        return answer.refuse(cx, why);
    }
    let Some(cwd) = controller.project_root().filter(|dir| dir.is_dir()) else {
        return answer.refuse(cx, no_workspace());
    };
    let Some(tab) = crate::terminal::open_with(&controller, &cwd, command.map(str::to_owned)) else {
        return answer.refuse(cx, gone());
    };
    let mut tail = TextTail::of(t("Terminal"), Vec::new(), TERMINAL_LINES);
    tail.session = Some(format!("{}-{}", workspace_id(prefix, &controller), tab.get()));
    tail.running = command.map(|command| ide_core::redact::redact(command).into_owned());
    answer.detail(cx, Ok(Detail::Text(tail)));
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
