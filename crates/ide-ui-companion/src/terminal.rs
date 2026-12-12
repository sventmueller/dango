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

    use crate::testing::{Room, answer, id_of, stage};
    use ide_companion::{Forwarded, Outcome, from_json};

    #[test]
    fn a_terminal_is_found_by_its_session_and_one_without_a_view_counts_as_closed() {
        let stage = stage(vec![Room::new(1, None).terminal(7, "zsh", None)]);
        let (cx, _) = stage.linked("mac");
        let session = format!("{}-7", id_of(&cx, "mac", 1));
        let (workspace, tab, title) = find(&cx, "mac", &session).unwrap();
        assert_eq!((workspace.id().get(), tab.get(), title.as_str()), (1, 7, "zsh"));
        assert!(find(&cx, "mac", &format!("{session}0")).is_none());
        assert!(find(&cx, "other", &session).is_none());
        let gone = Forwarded::refused(gone());
        for session in [session.as_str(), "mac-missing-1"] {
            let (sent, got) = answer();
            tail(&cx, "mac", session, sent);
            assert_eq!(got.try_recv().ok(), Some(gone.clone()));
            let (sent, got) = answer();
            interrupt(&cx, "mac", session, sent);
            assert_eq!(got.try_recv().ok(), Some(gone.clone()));
        }
    }

    #[test]
    fn a_line_is_typed_only_into_a_trusted_terminal_running_what_the_iphone_saw() {
        let stage = stage(vec![
            Room::new(1, None)
                .terminal(7, "zsh", None)
                .terminal(8, "vim", Some("vim notes")),
            Room::new(2, None).untrusted().terminal(3, "sh", None),
        ]);
        let (cx, _) = stage.linked("mac");
        let (trusted, untrusted) = (id_of(&cx, "mac", 1), id_of(&cx, "mac", 2));
        let typed = |session: String, text: &str, seen: Option<&str>| {
            let (sent, got) = answer();
            type_line(&cx, "mac", &session, text, seen, sent);
            got.try_recv().ok().map(|forwarded| forwarded.outcome)
        };
        let refused = |why: &str| Some(Outcome::Refused(why.to_owned()));
        assert_eq!(typed(format!("{trusted}-9"), "ls", None), refused(gone()));
        assert_eq!(typed(format!("{untrusted}-3"), "ls", None), refused(not_trusted()));
        assert_eq!(
            typed(format!("{trusted}-8"), ":q", None),
            refused(t("Im Terminal läuft gerade ein Befehl."))
        );
        assert_eq!(
            typed(format!("{trusted}-7"), "ls\nrm", None),
            refused(t("Die Zeile darf keine Zeilenumbrüche oder Steuerzeichen enthalten."))
        );
        assert_eq!(
            typed(format!("{trusted}-8"), ":q", Some("vim notes")),
            refused(gone()),
            "the line fits, but the terminal has no view to take it"
        );
        stage.runs_untrusted();
        assert_eq!(typed(format!("{untrusted}-3"), "ls", None), refused(gone()));
    }

    #[test]
    fn a_new_terminal_opens_in_the_workspace_folder_and_names_its_session() {
        let root = crate::testing::scratch("terminal-open");
        let stage = stage(vec![
            Room::new(1, Some(&root)),
            Room::new(2, Some(&root)).untrusted(),
            Room::new(3, None),
        ]);
        let (cx, _) = stage.linked("mac");
        let opened = |room: u64, command: Option<&str>| {
            let (sent, got) = answer();
            open(&cx, "mac", &id_of(&cx, "mac", room), command, sent);
            got.try_recv().unwrap()
        };
        assert_eq!(opened(2, None), Forwarded::refused(not_trusted()));
        assert_eq!(opened(3, None), Forwarded::refused(no_workspace()));
        assert_eq!(
            opened(1, Some("a\u{7}")).outcome,
            Outcome::Refused(t("Die Zeile darf keine Zeilenumbrüche oder Steuerzeichen enthalten.").to_owned())
        );
        let (sent, got) = answer();
        open(&cx, "mac", "mac-missing", None, sent);
        assert_eq!(got.try_recv().ok(), Some(Forwarded::refused(no_workspace())));
        assert!(stage.heard().is_empty(), "nothing opened yet");
        let done = opened(1, Some("PGPASSWORD=hunter22 psql"));
        assert_eq!(done.outcome, Outcome::Done);
        let Some(Detail::Text(tail)) = done.detail.as_deref().and_then(from_json::<Detail>) else {
            panic!("a terminal's lines: {done:?}")
        };
        assert_eq!(tail.session, Some(format!("{}-90", id_of(&cx, "mac", 1))));
        let running = tail.running.unwrap();
        assert!(
            running.starts_with("PGPASSWORD=") && !running.contains("hunter22"),
            "{running}"
        );
        assert_eq!(
            stage.heard(),
            [format!(
                "open terminal 1 {} Some(\"PGPASSWORD=hunter22 psql\")",
                root.display()
            )]
        );
    }
}
