//! A workspace edit over two open files and one no editor shows, as a rename makes it (E236): one ⌘Z takes it back
//! in all three and redo brings it back; once the closed file changed on disk since, ⌘Z takes back only the file it
//! was pressed in.

use std::time::Duration;

use ide_lsp::lsp_types::{
    DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier, Position, Range, TextDocumentEdit, TextEdit,
    WorkspaceEdit,
};

use super::super::helpers::{self, text_of, wait_until};
use super::super::{check, give_up};
use super::{SCENARIO, controller, open, root};
use crate::editor::{self, EditorTextView};

const A: &str = "joint-a.txt";
const B: &str = "joint-b.txt";
const CLOSED: &str = "joint-c.txt";
const FILES: [(&str, &str); 3] = [(A, "alpha"), (B, "beta"), (CLOSED, "gamma")];
/// Time for the undo groups of the edit to close, which happens once the event loop turned.
const GROUPS_CLOSE: Duration = Duration::from_millis(200);
/// Time an undo would take to reach the other files, for the check that it does not.
const WOULD_FOLLOW: Duration = Duration::from_millis(800);

fn line(name: &str, word: &str) -> String {
    format!("{name} {word}\n")
}

fn shown(file: &str) -> Option<objc2::rc::Retained<EditorTextView>> {
    controller().and_then(|c| editor::editor_for(&c, &root().join(file)))
}

fn text(file: &str) -> String {
    shown(file).map(|view| text_of(&view)).unwrap_or_default()
}

fn on_disk(file: &str) -> String {
    std::fs::read_to_string(root().join(file)).unwrap_or_default()
}

/// Whether the open files show and the closed one holds `word` after their names.
fn all_say(word: &str) -> bool {
    let [(a, a_name), (b, b_name), (closed, closed_name)] = FILES;
    text(a) == line(a_name, word) && text(b) == line(b_name, word) && on_disk(closed) == line(closed_name, word)
}

fn states() -> String {
    format!("{:?} {:?} {:?}", text(A), text(B), on_disk(CLOSED))
}

pub(super) fn run() {
    for (file, name) in FILES {
        if let Err(error) = std::fs::write(root().join(file), line(name, "old")) {
            return super::super::give_up_saying(
                SCENARIO,
                "the files of the joint edit are written",
                error.to_string(),
            );
        }
    }
    if open(A).is_none() || open(B).is_none() {
        return give_up(SCENARIO, "two files of the joint edit open in editors");
    }
    let documents = FILES
        .iter()
        .map(|(file, name)| {
            let start = u32::try_from(name.len() + 1).unwrap_or(0);
            TextDocumentEdit {
                text_document: OptionalVersionedTextDocumentIdentifier {
                    uri: ide_lsp::uri::from_path(&root().join(file)),
                    version: None,
                },
                edits: vec![OneOf::Left(TextEdit {
                    range: Range::new(Position::new(0, start), Position::new(0, start + 3)),
                    new_text: "new".into(),
                })],
            }
        })
        .collect();
    let edit = WorkspaceEdit {
        changes: None,
        document_changes: Some(DocumentChanges::Edits(documents)),
        change_annotations: None,
    };
    ide_ui_lsp::apply_workspace_edit(&root(), &edit, |applied| {
        check(
            "a workspace edit changes two open files and one no editor shows",
            applied.is_ok() && all_say("new"),
            format!("{applied:?}: {}", states()),
        );
        helpers::after(GROUPS_CLOSE, undo_whole);
    });
}

/// ⌘Z in the editor of the file changed last, whose step is the one on top.
fn undo_in_b(redo: bool) {
    let Some(view) = shown(B) else {
        return give_up(SCENARIO, "the joint edit's files stay open");
    };
    if let Some(window) = view.window() {
        window.makeFirstResponder(Some(&view));
    }
    if let Some(undo) = view.undoManager() {
        if redo {
            undo.redo();
        } else {
            undo.undo();
        }
    }
}

fn undo_whole() {
    undo_in_b(false);
    wait_until(
        || all_say("old"),
        |_| {
            check(
                "one ⌘Z takes a workspace edit back in all its files, also in the one no editor shows",
                all_say("old"),
                states(),
            );
            undo_in_b(true);
            wait_until(
                || all_say("new"),
                |_| {
                    check("redo brings the edit back in all its files", all_say("new"), states());
                    helpers::after(GROUPS_CLOSE, undo_after_change);
                },
            );
        },
    );
}

fn undo_after_change() {
    let changed = line("gamma", "changed");
    let _ = std::fs::write(root().join(CLOSED), &changed);
    undo_in_b(false);
    helpers::after(WOULD_FOLLOW, move || {
        check(
            "once a file of the edit changed since, ⌘Z takes back only the file it was pressed in",
            text(A) == line("alpha", "new") && text(B) == line("beta", "old") && on_disk(CLOSED) == changed,
            states(),
        );
        super::next(super::server_question);
    });
}
