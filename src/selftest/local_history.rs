//! The `local-history` scenario (E347): a file saved twice, then written from outside as an agent would while its
//! editor holds no unsaved text, keeps both saves in its local history; the sheet of "Lokaler Verlauf …" lists them,
//! shows the differences of the chosen one and restores the first as the editor's text in one undo step.

use std::path::PathBuf;

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSRange;

use super::helpers::{self, editor_in, editors, text_of, type_at, wait_until};
use super::{check, finish, give_up, snapshot};
use crate::editor::EditorTextView;

const SCENARIO: &str = "local-history";
const PROJECT: &str = "local-history-project";
const FILE: &str = "notes.txt";
const FIRST: &str = "first save\nzero\n";
const SECOND: &str = "second save\nfirst save\nzero\n";
const OUTSIDE: &str = "written by an agent\n";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn editor_view() -> Option<Retained<EditorTextView>> {
    editor_in(&*helpers::window_of(&root())?, &root().join(FILE))
}

fn send(view: &EditorTextView, action: objc2::runtime::Sel) {
    let app = NSApplication::sharedApplication(view.mtm());
    // SAFETY: An action the editor answers, sent to it with no sender, as its menu item or key sends it.
    unsafe { app.sendAction_to_from(action, Some(view), None) };
}

fn disk() -> String {
    std::fs::read_to_string(root().join(FILE)).unwrap_or_default()
}

/// Whether the editor holds `text`, saved.
fn saved_as(text: &'static str) -> impl Fn() -> bool {
    move || disk() == text && editor_view().is_some_and(|v| text_of(&v) == text && !v.document().is_dirty())
}

pub(crate) fn run() {
    let dir = match helpers::make_project(PROJECT, &[(FILE, "zero\n")]) {
        Ok(dir) => dir,
        Err(error) => return super::give_up_saying(SCENARIO, "the scenario's folder is made", error.to_string()),
    };
    let root = helpers::open_trusted(&dir);
    helpers::wait_for_editor(&root, &root.join(FILE), |view| {
        let Some(view) = view else {
            return give_up(SCENARIO, "the file opens in an editor");
        };
        type_at(&view, NSRange::new(0, 0), "first save\n");
        send(&view, objc2::sel!(ideSave:));
        wait_until(saved_as(FIRST), |first| {
            let Some(view) = editor_view() else {
                return give_up(SCENARIO, "the file's editor is open");
            };
            type_at(&view, NSRange::new(0, 0), "second save\n");
            send(&view, objc2::sel!(ideSave:));
            wait_until(saved_as(SECOND), move |second| {
                check("the file is saved twice", first && second, disk());
                outside();
            });
        });
    });
}

/// Another program writes the file while its editor holds no unsaved text, which takes the new text at once.
fn outside() {
    if let Err(error) = std::fs::write(root().join(FILE), OUTSIDE) {
        return super::give_up_saying(SCENARIO, "the file is written from outside", error.to_string());
    }
    wait_until(
        || editor_view().is_some_and(|v| text_of(&v) == OUTSIDE && ide_ui_editor::probe::history_versions(&v) >= 2),
        |ok| {
            let Some(view) = editor_view() else {
                return give_up(SCENARIO, "the file's editor is open");
            };
            check(
                "the clean editor takes the change from outside, and the history keeps both saves",
                ok,
                format!(
                    "{:?}, {} versions",
                    text_of(&view),
                    ide_ui_editor::probe::history_versions(&view)
                ),
            );
            send(&view, objc2::sel!(ideLocalHistory:));
            wait_until(
                || {
                    editor_view()
                        .and_then(|v| ide_ui_editor::probe::history_sheet(&v))
                        .is_some_and(|seen| seen.shown == Some(0) && seen.restorable)
                },
                sheet,
            );
        },
    );
}

/// The sheet lists the versions newest first and shows the differences of the newest; the oldest is picked.
fn sheet(shown: bool) {
    let Some(view) = editor_view() else {
        return give_up(SCENARIO, "the file's editor is open");
    };
    let seen = ide_ui_editor::probe::history_sheet(&view);
    check(
        "\"Lokaler Verlauf …\" shows a sheet with the versions and the differences of the newest to the editor's text",
        shown
            && seen.as_ref().is_some_and(|seen| {
                seen.titles.len() >= 2
                    && seen.differences.contains("second save")
                    && seen.differences.contains(OUTSIDE.trim())
            }),
        format!("{seen:?}"),
    );
    let oldest = seen.map_or(0, |seen| seen.titles.len().saturating_sub(1));
    ide_ui_editor::probe::pick_history_version(&view, oldest);
    wait_until(
        move || {
            editor_view()
                .and_then(|v| ide_ui_editor::probe::history_sheet(&v))
                .is_some_and(|seen| seen.shown == Some(oldest) && seen.restorable)
        },
        move |picked| {
            let Some(view) = editor_view() else {
                return give_up(SCENARIO, "the file's editor is open");
            };
            let seen = ide_ui_editor::probe::history_sheet(&view);
            check(
                "picking the oldest version shows its differences",
                picked
                    && seen.as_ref().is_some_and(|seen| {
                        seen.differences.contains("first save") && !seen.differences.contains("second save")
                    }),
                format!("{seen:?}"),
            );
            if let Some(window) = view.window() {
                snapshot(&window, "local-history-sheet");
            }
            ide_ui_editor::probe::restore_history_version(&view);
            wait_until(|| editor_view().is_some_and(|v| text_of(&v) == FIRST), restored);
        },
    );
}

/// The first version is the editor's text, unsaved, and one undo brings back the text from outside.
fn restored(ok: bool) {
    let Some(view) = editor_view() else {
        return give_up(SCENARIO, "the file's editor is open");
    };
    check(
        "\"Wiederherstellen\" makes the first version the editor's text, unsaved, and closes the sheet",
        ok && view.document().is_dirty() && ide_ui_editor::probe::history_sheet(&view).is_none(),
        text_of(&view),
    );
    let Some(undo) = view.undoManager() else {
        return give_up(SCENARIO, "the editor has an undo manager");
    };
    undo.undo();
    check(
        "one undo step brings back the text from outside",
        text_of(&view) == OUTSIDE,
        text_of(&view),
    );
    let saved = ide_ui_editor::probe::save_all(&editors());
    check("every editor is saved before quitting", saved, "");
    finish(SCENARIO);
}
