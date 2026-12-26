//! Inserting a snippet and visiting its tab stops with Tab, for as long as the selection stays within it.

use std::ops::Range;

use ide_document::Change;
use ide_snippets::syntax::Snippet;

use crate::editor::Editor;
use crate::held::completion::Session;
use crate::state::ViewState;

/// Keeps the snippet being filled in on its text while that is edited.
pub(crate) fn shift(state: &mut ViewState, change: &Change) {
    if let Some(session) = &mut state.snippet {
        session.shift(change);
    }
}

/// The selection of `view` moved: a snippet it left is no longer filled in.
pub(super) fn moved(view: &dyn Editor) {
    let selection = selection(view);
    // Code that moves the selection while it holds the state is no user leaving the snippet, and Tab looks again.
    if let Ok(mut state) = view.lsp().try_borrow_mut() {
        state.snippet.take_if(|session| !session.holds(&selection));
    }
}

fn selection(view: &dyn Editor) -> Range<usize> {
    let selection = view.selectedRange();
    selection.location..selection.location + selection.length
}

/// Selects the next tab stop of the snippet being filled in; whether there was one.
pub(super) fn next(view: &dyn Editor) -> bool {
    moved(view);
    let stop = {
        let mut state = view.lsp().borrow_mut();
        let Some(session) = &mut state.snippet else {
            return false;
        };
        if session.stops.is_empty() {
            state.snippet = None;
            return false;
        }
        let stop = session.stops.remove(0);
        if session.stops.is_empty() {
            state.snippet = None;
        }
        stop
    };
    view.select_places(stop);
    true
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Puts `snippet` in place of the UTF-16 range `main`, with the edits `extra` elsewhere, as one undoable step, and
/// selects its first tab stop.
pub(super) fn put(view: &dyn Editor, main: Range<usize>, snippet: &Snippet, extra: Vec<(Range<usize>, String)>) {
    let mut edits = vec![(main.clone(), snippet.text.clone())];
    let shift: isize = extra
        .iter()
        .filter(|(range, _)| range.end <= main.start)
        .map(|(range, text)| isize::try_from(utf16_len(text)).unwrap_or(0) - isize::try_from(range.len()).unwrap_or(0))
        .sum();
    edits.extend(
        extra
            .into_iter()
            .filter(|(range, _)| range.end <= main.start || range.start >= main.end),
    );
    crate::edits::apply_text_edits(view, edits);
    let base = main.start.saturating_add_signed(shift);
    let base = u32::try_from(base).unwrap_or(u32::MAX);
    let place = |at: u32| usize::try_from(base.saturating_add(at)).unwrap_or(0);
    let within = place(0)..place(u32::try_from(utf16_len(&snippet.text)).unwrap_or(u32::MAX));
    let mut stops: Vec<Vec<Range<usize>>> = snippet
        .tabstops
        .iter()
        .filter(|stop| !stop.spans.is_empty())
        .map(|stop| {
            stop.spans
                .iter()
                .map(|span| place(span.start)..place(span.end))
                .collect()
        })
        .collect();
    if stops.is_empty() {
        return;
    }
    let first = stops.remove(0);
    view.select_places(first);
    view.lsp().borrow_mut().snippet = (!stops.is_empty()).then_some(Session { stops, within });
}
