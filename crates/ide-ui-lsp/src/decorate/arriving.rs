//! Diagnostics that arrive by the thousand, as a server sends them for a long file full of errors: they become marks
//! and find their lines off the main thread, on the text as it was, and move along the edits made meanwhile before
//! they show.

use std::sync::Arc;

use ide_document::Change;
use ide_lsp::lsp_types::Diagnostic;
use ide_ui_common::util::main_soon;

use super::blocks::Blocks;
use super::{LineMarks, Mark, lines_of_marks, marks_of, shift_marks, show_marks};
use crate::EditorSerial;
use crate::editor::Editor;
use crate::host;

/// From how many diagnostics on they are converted off the main thread; fewer show at once.
const OFF_MAIN: usize = 500;

/// The conversions under way: the number of the latest, and per server slot the one that counts with the edits made
/// since its text was taken.
#[derive(Debug, Default)]
pub(crate) struct Arriving {
    issued: u64,
    pending: Vec<(u64, u64, Vec<Change>)>,
}

impl Arriving {
    /// The server of slot `source` sent diagnostics that show at once: one of its conversions under way no longer
    /// counts.
    pub(crate) fn forget(&mut self, source: u64) {
        self.pending.retain(|(slot, _, _)| *slot != source);
    }

    fn start(&mut self, source: u64) -> u64 {
        self.forget(source);
        self.issued += 1;
        self.pending.push((source, self.issued, Vec::new()));
        self.issued
    }

    /// The edits since conversion `ticket` of `source` took its text, unless a later one replaced it.
    fn finish(&mut self, source: u64, ticket: u64) -> Option<Vec<Change>> {
        let at = self
            .pending
            .iter()
            .position(|(slot, number, _)| *slot == source && *number == ticket)?;
        Some(self.pending.swap_remove(at).2)
    }
}

/// The document changed as `change` says, which the marks of the conversions under way follow once they are done.
pub(crate) fn edited(arriving: &mut Arriving, change: &Change) {
    for (_, _, changes) in &mut arriving.pending {
        changes.push(change.clone());
    }
}

/// Shows `diagnostics` of the server of slot `source` in `view`, as `set_diagnostics_from` does; many are converted
/// on a worker first.
pub(crate) fn arrived(view: &dyn Editor, source: u64, diagnostics: Arc<[Diagnostic]>) {
    if diagnostics.len() < OFF_MAIN {
        return super::set_diagnostics_from(view, source, &diagnostics);
    }
    let text = view.document().text().clone();
    let (serial, ticket) = {
        let mut state = view.lsp().borrow_mut();
        (state.serial, state.arriving.start(source))
    };
    let kept = diagnostics.clone();
    let asked = ide_core::lane::WORK.ask(
        move || {
            let marks = marks_of(&text, source, &diagnostics);
            let lines = lines_of_marks(&text, marks.iter().map(|m| (m.range.start, m)));
            (marks, lines)
        },
        move |converted| main_soon(move || converted_marks(serial, source, ticket, converted)),
    );
    if asked.is_err() {
        super::set_diagnostics_from(view, source, &kept);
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

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::*;

    #[test]
    fn only_the_latest_conversion_of_a_server_counts_and_hears_of_the_edits_since() {
        let mut document = Document::untitled("ab\n");
        let mut arriving = Arriving::default();
        let first = arriving.start(1);
        let other = arriving.start(2);
        let latest = arriving.start(1);
        let change = document
            .apply(Edit {
                range_utf16: 0..0,
                text: "x".into(),
            })
            .unwrap();
        edited(&mut arriving, &change);
        assert_eq!(arriving.finish(1, first), None, "replaced by a later list");
        assert_eq!(arriving.finish(1, latest).map(|edits| edits.len()), Some(1));
        arriving.forget(2);
        assert_eq!(arriving.finish(2, other), None, "a list shown at once replaced it");
    }
}
