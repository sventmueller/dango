//! Diagnostics that arrive by the thousand, as a server sends them for a long file full of errors: they become marks
//! and find their lines off the main thread, on the text as it was, and move along the edits made meanwhile before
//! they show.

use std::sync::Arc;

use ide_lsp::lsp_types::Diagnostic;
use ide_ui_common::util::main_soon;

use super::{lines_of_marks, marks_of, shift_marks, show_marks};
use crate::EditorSerial;
use crate::editor::Editor;
use crate::held::blocks::Blocks;
use crate::held::marks::{LineMarks, Mark};
use crate::host;

/// From how many diagnostics on they are converted off the main thread; fewer show at once.
const OFF_MAIN: usize = 500;

/// Shows `diagnostics` of the server of slot `source` in `view`, as `set_diagnostics_from` does; many are converted
/// on a worker first.
pub(crate) fn arrived(view: &dyn Editor, source: u64, diagnostics: Arc<[Diagnostic]>) {
    published(view, source, None, diagnostics);
}

/// `arrived` for `diagnostics` of `version` of the text, if the server named one: they follow the edits made since.
pub(crate) fn published(view: &dyn Editor, source: u64, version: Option<i32>, diagnostics: Arc<[Diagnostic]>) {
    let now = view.document().revision();
    let since = view.lsp().borrow().recent.since(version, now);
    if diagnostics.len() < OFF_MAIN {
        return super::set_diagnostics_since(view, source, &diagnostics, &since);
    }
    let text = view.document().text().clone();
    let (serial, ticket) = {
        let mut state = view.lsp().borrow_mut();
        (state.serial, state.arriving.start(source))
    };
    let kept = diagnostics.clone();
    let asked = ide_core::lane::WORK.ask(
        move || {
            let marks = marks_of(&text, source, &diagnostics, &since);
            let lines = lines_of_marks(&text, marks.iter().map(|m| (m.range.start, m)));
            (marks, lines)
        },
        move |converted| main_soon(move || converted_marks(serial, source, ticket, converted)),
    );
    if asked.is_err() {
        let since = view.lsp().borrow().recent.since(version, now);
        super::set_diagnostics_since(view, source, &kept, &since);
    }
}

/// Conversion `ticket` of the diagnostics of `source` for the editor `serial` is done, or `None` after a panic.
fn converted_marks(serial: EditorSerial, source: u64, ticket: u64, converted: Option<(Vec<Mark>, LineMarks)>) {
    let Some(view) = host::find_editor(serial) else {
        return;
    };
    let Some(edits) = view.lsp().borrow_mut().arriving.finish(source, ticket) else {
        return;
    };
    let Some((marks, lines)) = converted else {
        ide_ui_common::diag::report("converting a language server's diagnostics", "the conversion panicked");
        return;
    };
    let mut marks = Blocks::from(marks);
    for change in &edits {
        shift_marks(&mut marks, change);
    }
    let marks = marks.into_vec();
    let same_lines = edits
        .iter()
        .all(|c| c.start.line == c.old_end.line && c.start.line == c.new_end.line);
    show_marks(&*view, source, marks, same_lines.then_some(lines));
}
