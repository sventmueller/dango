//! Writes of an agent in the `conflict` scenario (E236), which replace a file by renaming a new one over it: an editor
//! with unsaved text keeps it and gets the bar; a clean one takes the file's text and keeps its caret on its text, the
//! first line on screen and its undo, back over the write to the typing before it.

use objc2_foundation::NSRange;
use splat_i18n::t;

use super::super::helpers::{editor, text_of, type_at, wait_until};
use super::super::{check, give_up};
use super::{SCENARIO, bar_of, controller, dirty, press, root, text};
use crate::editor::EditorTextView;

const DIRTY: &str = "agent-dirty.txt";
const CLEAN: &str = "agent-clean.txt";
const LINES: usize = 200;
/// The line typed into before saving, the one shown first and the one the caret is on, before the agent's write.
const TYPED: usize = 150;
const TOP: usize = 100;
const CARET: usize = 120;

fn numbered() -> String {
    (0..LINES).map(|n| format!("Zeile {n}\n")).collect()
}

/// Replaces `name` as agents write: a new file renamed over it.
fn write_as_agent(name: &str, text: &str) {
    let temp = root().join(format!(".{name}.tmp"));
    let _ = std::fs::write(&temp, text);
    let _ = std::fs::rename(&temp, root().join(name));
}

fn clean_view() -> Option<objc2::rc::Retained<EditorTextView>> {
    controller().and_then(|c| editor(&c, CLEAN))
}

/// The line of the caret, its column in UTF-16 and the selection's length.
fn caret(view: &EditorTextView) -> (usize, usize, usize) {
    let selected = view.selectedRange();
    let document = view.document();
    let text = document.text();
    let line = text
        .utf16_to_byte(selected.location)
        .map(|byte| text.line_of(byte))
        .unwrap_or(usize::MAX);
    let start = view.line_start(line).unwrap_or(0);
    (line, selected.location.saturating_sub(start), selected.length)
}

/// The text of the first line on screen.
fn top_line(view: &EditorTextView) -> String {
    let text = text_of(view);
    crate::editor::top_byte(view)
        .and_then(|byte| text.get(byte..))
        .and_then(|rest| rest.lines().next())
        .unwrap_or_default()
        .to_string()
}

pub(super) fn run() {
    let _ = std::fs::write(root().join(DIRTY), "eins\nzwei\n");
    let _ = std::fs::write(root().join(CLEAN), numbered());
    let Some(window) = controller() else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    window.tabs().open_file(&root().join(DIRTY));
    window.tabs().open_file(&root().join(CLEAN));
    wait_until(
        || controller().is_some_and(|c| editor(&c, DIRTY).is_some() && editor(&c, CLEAN).is_some()),
        |opened| {
            if opened {
                prepare();
            } else {
                give_up(SCENARIO, "the files an agent writes open in editors");
            }
        },
    );
}

/// Unsaved text in one editor; in the other a saved edit, a line scrolled to the top and the caret further down.
fn prepare() {
    let (Some(controller), Some(clean)) = (controller(), clean_view()) else {
        return give_up(SCENARIO, "the files an agent writes stay open");
    };
    if let Some(view) = editor(&controller, DIRTY) {
        type_at(&view, NSRange::new(0, 0), ">");
    }
    type_at(&clean, NSRange::new(clean.line_start(TYPED).unwrap_or(0), 0), "neu ");
    ide_ui_editor::probe::save_view(&clean);
    let saved = text_of(&clean);
    if let Some(byte) = saved.match_indices('\n').nth(TOP - 1).map(|(at, _)| at + 1) {
        ide_ui_editor::probe::scroll_to_byte(&clean, byte);
    }
    clean.setSelectedRange(NSRange::new(clean.line_start(CARET).unwrap_or(0) + 2, 0));
    let before = (caret(&clean), top_line(&clean));
    let written = format!(
        "Neue erste Zeile\n{}",
        saved.replace("Zeile 190\n", "Zeile 190 geändert\n")
    );
    write_as_agent(DIRTY, "eins\nzwei\ndrei\n");
    write_as_agent(CLEAN, &written);
    let arrived = written.clone();
    wait_until(
        move || text(CLEAN) == arrived && bar_of(DIRTY).is_some(),
        move |_| followed(&saved, &written, before),
    );
}

fn followed(saved: &str, written: &str, before: ((usize, usize, usize), String)) {
    check(
        "an agent's write over a file with unsaved text keeps the text and shows the bar",
        text(DIRTY) == ">eins\nzwei\n" && dirty(DIRTY) && bar_of(DIRTY).is_some(),
        format!("{:?}, {:?}", text(DIRTY), bar_of(DIRTY)),
    );
    let Some(clean) = clean_view() else {
        return give_up(SCENARIO, "the clean file an agent wrote stays open");
    };
    let after = (caret(&clean), top_line(&clean));
    let ((line, column, length), top) = &before;
    check(
        "an agent's write over a clean file shows the file's text, the caret and the first line on screen stay on their text",
        text_of(&clean) == written
            && !dirty(CLEAN)
            && bar_of(CLEAN).is_none()
            && after.0 == (line + 1, *column, *length)
            && *line == CARET
            && after.1 == *top
            && !top.is_empty(),
        format!(
            "caret {:?} → {:?}, first line {top:?} → {:?}",
            before.0, after.0, after.1
        ),
    );
    let Some(undo) = clean.undoManager() else {
        return give_up(SCENARIO, "the clean file's editor has an undo manager");
    };
    undo.undo();
    let over_write = text_of(&clean);
    undo.undo();
    let over_typing = text_of(&clean);
    undo.redo();
    undo.redo();
    check(
        "the editor keeps its undo: ⌘Z takes the agent's write back, then the typing before it, and redo brings both",
        over_write == saved && over_typing == numbered() && text_of(&clean) == written && !dirty(CLEAN),
        format!(
            "{} lines, then {} lines",
            over_write.lines().count(),
            over_typing.lines().count()
        ),
    );
    press(DIRTY, t("Version von der Platte laden"));
    super::close_with_key();
}
