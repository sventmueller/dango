//! The problems failed commands printed, as marks in the editor with the source "Terminal" (E349): each terminal
//! is a source of its own, a run of the same command in the same folder replaces its marks, a successful one takes
//! them away, and so does closing the terminal. Editors opened later show what is marked for their file.

use std::path::{Path, PathBuf};

use ide_ui_editor::EditorTextView;
use ide_ui_lsp::Reported;
use ide_ui_terminal::{FileProblem, Finished};
use ide_window_model::problems::Marked;
use ide_window_model::terminals::marks::Report;
use splat_i18n::t;

use crate::context::AppContext;

/// The diagnostics sources of terminals, apart from the language servers' slots below and the Tests panel's above.
const SOURCES: u64 = 1 << 62;

fn source(view: u64) -> u64 {
    SOURCES | view
}

/// A command of view `view` finished: the editors of the files whose marks changed show them anew.
pub(crate) fn finished(cx: &AppContext, view: u64, finished: Finished) {
    let changed = cx.terminals().problems().take(view, report_of(finished));
    show(cx, view, &changed);
    if !changed.is_empty() {
        crate::problems::changed(cx);
    }
}

/// View `view` closes: its marks leave the editors.
pub(crate) fn forget(cx: &AppContext, view: u64) {
    let changed = cx.terminals().problems().forget(view);
    show(cx, view, &changed);
    if !changed.is_empty() {
        crate::problems::changed(cx);
    }
}

/// The editor `editor` opened: it shows what the terminals mark in its file.
pub(crate) fn opened(cx: &AppContext, editor: &EditorTextView) {
    let Some(path) = editor.document().path().map(Path::to_path_buf) else {
        return;
    };
    let problems = cx.terminals().problems();
    for view in problems.views_marking(&path) {
        ide_ui_lsp::show_reported(editor, source(view), t("Terminal"), &reported(cx, view, &path));
    }
}

/// Shows the marks of view `view` in the editors of `files`, sorted.
fn show(cx: &AppContext, view: u64, files: &[PathBuf]) {
    if files.is_empty() {
        return;
    }
    for editor in ide_ui_editor::all_editors() {
        let Some(path) = editor.document().path().map(Path::to_path_buf) else {
            continue;
        };
        if files.binary_search(&path).is_ok() {
            let marks = reported(cx, view, &path);
            ide_ui_lsp::show_reported(&*editor, source(view), t("Terminal"), &marks);
        }
    }
}

/// `finished` as the marks take it in; a command that succeeded marks nothing.
fn report_of(finished: Finished) -> Report {
    let marks = if finished.failed { finished.problems } else { Vec::new() };
    Report {
        session: finished.session,
        block: finished.block,
        command: finished.command,
        folder: finished.folder,
        marks: (marks.into_iter())
            .map(|FileProblem { path, problem }| {
                let marked = Marked {
                    line: problem.line,
                    column: problem.column,
                    warning: problem.severity == ide_terminal::problems::Severity::Warning,
                    message: problem.message,
                };
                (path, marked)
            })
            .collect(),
    }
}

/// What view `view` marks in `path`, as the editors show it.
fn reported(cx: &AppContext, view: u64, path: &Path) -> Vec<Reported> {
    (cx.terminals().problems().marks(view, path).into_iter())
        .map(|mark| Reported {
            line: mark.line,
            column: mark.column,
            warning: mark.warning,
            message: mark.message,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ide_terminal::problems::{Problem, Severity};

    use super::*;

    #[test]
    fn only_a_command_that_failed_marks_what_it_printed() {
        let finished = |failed| Finished {
            session: 1,
            block: 2,
            command: "cargo build".into(),
            folder: PathBuf::from("/work"),
            failed,
            problems: vec![FileProblem {
                path: PathBuf::from("/work/a.rs"),
                problem: Problem {
                    path: "a.rs".into(),
                    line: 3,
                    column: Some(2),
                    severity: Severity::Warning,
                    message: "oops".into(),
                },
            }],
        };
        assert!(report_of(finished(false)).marks.is_empty());
        let report = report_of(finished(true));
        let [(path, mark)] = report.marks.as_slice() else {
            panic!("one mark expected");
        };
        assert_eq!(path, Path::new("/work/a.rs"));
        assert!(mark.warning && mark.line == 3);
    }
}
