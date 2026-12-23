//! A terminal's last lines for the iPhone, stopping what it runs (E253), a line, keys or a text typed into it
//! (E259, E501) and a new terminal that runs a command.

use ide_companion::{Action, Detail, TERMINAL_LINES, TextTail, Typing, Unfit};
use ide_core::explain::Explained;
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;
use splat_i18n::t;

use super::answer::Answer;
use ide_ui_common::workspace_host::{TabId, Workspace};

use super::commands::{find_workspace, no_workspace, not_trusted, runs};
use crate::State;
use crate::host::{sidebar_host, terminals_host};
use crate::snapshot::workspace_id;

/// How many bytes of the terminal's lines the Mac reads at most.
const TAIL_BYTES: usize = 256 * 1024;

fn gone() -> &'static str {
    t("Das Terminal ist auf dem Mac nicht mehr offen.")
}

/// The workspace, the tab and the title of the terminal the iPhone knows as `session`.
pub(super) fn find(cx: &State, prefix: &str, session: &str) -> Option<(Workspace, TabId, String)> {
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
fn live(workspace: Workspace, tab: TabId) -> Option<Retained<TerminalView>> {
    terminals_host().terminal_view(workspace, tab)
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
    terminals_host()
        .running(workspace, tab)
        .map(|running| ide_core::redact::redact(&running).into_owned())
}

/// Why line `text` may not be typed into a terminal running `now` when the iPhone saw it run `seen`, if it may not.
fn refusal(text: &str, seen: Option<&str>, now: Option<&str>) -> Option<&'static str> {
    if text.chars().any(|c| c.is_control() && c != '\t') {
        return Some(t("Die Zeile darf keine Zeilenumbrüche oder Steuerzeichen enthalten."));
    }
    moved_on(seen, now)
}

/// Why nothing may be typed into a terminal running `now` when the iPhone saw it run `seen`, if it may not.
fn moved_on(seen: Option<&str>, now: Option<&str>) -> Option<&'static str> {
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

/// Types what `action`, an [`Action::TypeKeys`] or an [`Action::TypeText`], says.
pub(super) fn carry_out(cx: &State, prefix: &str, action: &Action, answer: Answer) {
    if let Some(typing) = action.typing() {
        type_into(cx, prefix, typing, answer);
    }
}

/// Presses the keys or pastes the text of `typing` in terminal `session`, under the conditions of [`type_line`].
fn type_into(cx: &State, prefix: &str, (session, typing, seen): (&str, Typing<'_>, Option<&str>), answer: Answer) {
    let Some((workspace, tab, _)) = find(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    if !runs(workspace) {
        return answer.refuse(not_trusted());
    }
    if let Err(unfit) = typing.check() {
        return answer.refuse(match unfit {
            Unfit::TooManyKeys => t("Das sind zu viele Tasten auf einmal."),
            Unfit::ControlCharacters => t("Der Text darf keine Steuerzeichen enthalten."),
        });
    }
    if let Some(why) = moved_on(seen, running_of(workspace, tab).as_deref()) {
        return answer.refuse(why);
    }
    let sent =
        live(workspace, tab).and_then(|view| view.with_session(|s| s.type_bytes(typing.bytes(&s.input_modes()))));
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
    let Some(cwd) = workspace
        .project_root()
        .filter(|dir| !ide_ui_common::disk::folder_gone(dir))
    else {
        return answer.refuse(no_workspace());
    };
    let Some(tab) = terminals_host().open_terminal(workspace, &cwd, command.map(str::to_owned)) else {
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
    fn keys_and_texts_go_only_where_a_line_would() {
        use ide_companion::{MOST_KEYS, TypedKey};
        let stage = stage(vec![
            Room::new(1, None).terminal(8, "claude", Some("claude")),
            Room::new(2, None).untrusted().terminal(3, "sh", None),
        ]);
        let (cx, _) = stage.linked("mac");
        let (trusted, untrusted) = (id_of(&cx, "mac", 1), id_of(&cx, "mac", 2));
        let typed = |session: String, typing: Typing<'_>, seen: Option<&str>| {
            let (sent, got) = answer();
            type_into(&cx, "mac", (&session, typing, seen), sent);
            got.try_recv().ok().map(|forwarded| forwarded.outcome)
        };
        let refused = |why: &str| Some(Outcome::Refused(why.to_owned()));
        let up = Typing::Keys(&[TypedKey::Up]);
        let text = |text| Typing::Text { text, enter: true };
        assert_eq!(typed(format!("{trusted}-9"), up, None), refused(gone()));
        assert_eq!(typed(format!("{untrusted}-3"), up, None), refused(not_trusted()));
        let claude = || format!("{trusted}-8");
        assert_eq!(
            typed(claude(), text("a\nb"), None),
            refused(t("Im Terminal läuft gerade ein Befehl."))
        );
        assert_eq!(
            typed(claude(), text("a\u{1b}[A"), Some("claude")),
            refused(t("Der Text darf keine Steuerzeichen enthalten."))
        );
        assert_eq!(
            typed(claude(), Typing::Keys(&[TypedKey::Up; MOST_KEYS + 1]), Some("claude")),
            refused(t("Das sind zu viele Tasten auf einmal."))
        );
        assert_eq!(
            typed(claude(), text("a\nb"), Some("claude")),
            refused(gone()),
            "the text fits, but the terminal has no view to take it"
        );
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
