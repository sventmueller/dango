//! A workspace edit over two open files and one no editor shows, as a rename makes it (E236): one ⌘Z takes it back
//! in all three and redo brings it back; once the closed file changed on disk since, ⌘Z takes back only the file it
//! was pressed in; and an edit over two panes of one tab, which share its undo, goes back when what it was made for
//! failed.

use std::time::Duration;

use ide_lsp::lsp_types::{
    DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier, Position, Range, TextDocumentEdit, TextEdit,
    WorkspaceEdit,
};

use super::super::helpers::{self, text_of, wait_until};
use super::super::{check, give_up};
use super::{SCENARIO, controller, root};
use crate::editor::EditorTextView;
use crate::selftest::helpers::{editor_in, servers};

const A: &str = "joint-a.txt";
const B: &str = "joint-b.txt";
const CLOSED: &str = "joint-c.txt";
const FILES: [(&str, &str); 3] = [(A, "alpha"), (B, "beta"), (CLOSED, "gamma")];
/// How long the other files are watched for an undo reaching them, for the check that it does not.
const WOULD_FOLLOW: Duration = Duration::from_millis(800);

fn line(name: &str, word: &str) -> String {
    format!("{name} {word}\n")
}

fn shown(file: &str) -> Option<objc2::rc::Retained<EditorTextView>> {
    controller().and_then(|c| editor_in(&c, &root().join(file)))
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
    if helpers::open_file(&root(), A).is_none() || helpers::open_file(&root(), B).is_none() {
        return give_up(SCENARIO, "two files of the joint edit open in editors");
    }
    ide_ui_lsp::probe::apply_workspace_edit(&servers(), &root(), &edit(&FILES), |applied| {
        check(
            "a workspace edit changes two open files and one no editor shows",
            applied.is_ok() && all_say("new"),
            format!("{applied:?}: {}", states()),
        );
        helpers::next_turn(undo_whole);
    });
}

/// The edit that turns `old` into `new` in `files`, each with the name its line begins with.
fn edit(files: &[(&str, &str)]) -> WorkspaceEdit {
    let documents = files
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
    WorkspaceEdit {
        changes: None,
        document_changes: Some(DocumentChanges::Edits(documents)),
        change_annotations: None,
    }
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
                    helpers::next_turn(undo_after_change);
                },
            );
        },
    );
}

fn undo_after_change() {
    let changed = line("gamma", "changed");
    let _ = std::fs::write(root().join(CLOSED), &changed);
    undo_in_b(false);
    let kept = changed.clone();
    let others_kept = move || text(A) == line("alpha", "new") && on_disk(CLOSED) == kept;
    helpers::stays(WOULD_FOLLOW, others_kept, move |kept| {
        check(
            "once a file of the edit changed since, ⌘Z takes back only the file it was pressed in",
            kept && text(B) == line("beta", "old") && on_disk(CLOSED) == changed,
            states(),
        );
        super::next(take_back_in_panes);
    });
}

fn take_back_in_panes() {
    const PANES: [(&str, &str); 2] = [("joint-left.txt", "left"), ("joint-right.txt", "right")];
    let [(left, _), (right, _)] = PANES;
    for (file, name) in PANES {
        let _ = std::fs::write(root().join(file), line(name, "old"));
    }
    let opened = helpers::open_file(&root(), left).is_some();
    if let Some(controller) = controller() {
        controller
            .tabs()
            .open_file_beside(&root().join(right), crate::window::panes::Side::Right);
    }
    wait_until(
        move || shown(right).is_some(),
        move |beside| {
            if !opened || !beside {
                return give_up(SCENARIO, "two files open in panes of one tab");
            }
            ide_ui_lsp::probe::apply_and_take_back(&servers(), &root(), &edit(&PANES), move |back| {
                check(
                    "an edit over two panes of one tab goes back in both when what it was made for failed",
                    back && text(left) == line("left", "old") && text(right) == line("right", "old"),
                    format!("back {back}: {:?} {:?}", text(left), text(right)),
                );
                super::next(super::server_question);
            });
        },
    );
}
