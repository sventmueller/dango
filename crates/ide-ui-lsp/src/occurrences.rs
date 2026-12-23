//! The other places of the symbol at the caret (E370): once the caret rests, the first server of the editor that
//! offers it is asked for them, and they are marked behind the text, reads and writes in two tones. A move off them or
//! an edit takes the marks away; an answer to an older question or for an older text is dropped.

use std::ops::Range;
use std::time::{Duration, Instant};

use ide_document::Revision;
use ide_lsp::{Occurrence, Ticket};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSColor;

use super::{servers_of, text};
use crate::EditorSerial;
use crate::editor::Editor;
use ide_ui_common::util::{main_after, main_soon};

/// How long the caret rests before the server is asked.
const REST: Duration = Duration::from_millis(150);

/// The places marked in an editor.
struct Shown {
    revision: Revision,
    /// UTF-16 ranges, each with whether the symbol is written there.
    places: Vec<(Range<usize>, bool)>,
}

/// What the marks of one editor are doing.
#[derive(Default)]
pub(crate) struct State {
    /// Counts caret moves and edits, so that an answer to an older question is dropped.
    asked: u64,
    ticket: Option<Ticket>,
    /// When the caret will have rested long enough, while a timer waits for it.
    rest_until: Option<Instant>,
    shown: Option<Shown>,
}

/// Whether the marks `shown` still stand for the caret at `caret` in revision `revision`: the text is the same and the
/// caret is on one of them.
fn still_fits(shown: &Shown, revision: Revision, caret: usize) -> bool {
    shown.revision == revision
        && shown
            .places
            .iter()
            .any(|(range, _)| range.start <= caret && caret <= range.end)
}

/// Whether an answer to question `asked` about revision `revision` is the one the editor waits for.
fn current(state: &State, asked: u64, revision: Revision, now: Revision) -> bool {
    state.asked == asked && revision == now
}

/// The places of `found` in `text`, sorted, empty ones and repeats left out.
fn places(text: &ide_document::Text, found: &[Occurrence]) -> Vec<(Range<usize>, bool)> {
    let mut places: Vec<(Range<usize>, bool)> = found
        .iter()
        .map(|o| (text::range(text, o.range), o.write))
        .filter(|(range, _)| !range.is_empty())
        .collect();
    places.sort_by_key(|(range, write)| (range.start, range.end, !write));
    places.dedup_by(|b, a| a.0 == b.0);
    places
}

/// The caret of `view` moved: questions under way end, marks it left go, and a rest asks again.
pub(crate) fn moved(view: &dyn Editor) {
    let selection = view.selectedRange();
    let revision = view.document().revision();
    let (serial, waiting, stale) = {
        let Ok(mut view_state) = view.lsp().try_borrow_mut() else {
            // Moved from inside code that holds the state: the move counts once that code is done.
            let serial = view.serial();
            main_soon(move || {
                if let Some(view) = crate::host::find_editor(serial) {
                    moved(&*view);
                }
            });
            return;
        };
        let serial = view_state.serial;
        let state = &mut view_state.occurrences;
        state.asked += 1;
        if let Some(ticket) = state.ticket.take() {
            ticket.cancel();
        }
        let stale = state
            .shown
            .take_if(|shown| selection.length > 0 || !still_fits(shown, revision, selection.location));
        let waiting = state.rest_until.replace(Instant::now() + REST).is_some();
        (serial, waiting, stale)
    };
    if let Some(stale) = stale {
        unmark(view, &stale);
    }
    if !waiting {
        main_after(REST, move || rested(serial));
    }
}

/// The text of `view` changed: its marks no longer lie on the symbol, so they go before the caret rests again.
pub(crate) fn edited(view: &dyn Editor, change: &ide_document::Change) {
    let stale = {
        let mut view_state = view.lsp().borrow_mut();
        view_state.occurrences.asked += 1;
        view_state.occurrences.shown.take()
    };
    if let Some(mut stale) = stale {
        for (range, _) in &mut stale.places {
            if !crate::follow(range, change) {
                range.end = range.start;
            }
        }
        unmark(view, &stale);
    }
}

/// The timer of the editor `serial` fired: it asks once the caret rested, and waits on while it still moves.
fn rested(serial: EditorSerial) {
    let Some(view) = crate::host::find_editor(serial) else {
        return;
    };
    let Some(until) = view.lsp().borrow().occurrences.rest_until else {
        return;
    };
    let now = Instant::now();
    if now < until {
        main_after(until - now, move || rested(serial));
        return;
    }
    view.lsp().borrow_mut().occurrences.rest_until = None;
    request(&*view);
}

/// Asks the first server of `view` that offers it for the places of the symbol at the caret, unless the marks shown
/// are still for it.
fn request(view: &dyn Editor) {
    let selection = view.selectedRange();
    if selection.length > 0 {
        return;
    }
    let state = crate::state_of(view);
    let Some((_, server, uri)) = servers_of(&state, view)
        .into_iter()
        .find(|(_, server, _)| server.offers("documentHighlightProvider", "textDocument/documentHighlight"))
    else {
        return;
    };
    let revision = view.document().revision();
    let Some(position) = text::position(view.document().text(), selection.location) else {
        return;
    };
    let (serial, asked) = {
        let view_state = view.lsp().borrow();
        if view_state.occurrences.shown.is_some() {
            return;
        }
        (view_state.serial, view_state.occurrences.asked)
    };
    let ticket = server.document_highlights(&uri, position, move |answer| {
        if let Ok(found) = answer {
            main_soon(move || arrived(serial, asked, revision, &found));
        }
    });
    if let Ok(ticket) = ticket {
        view.lsp().borrow_mut().occurrences.ticket = Some(ticket);
    }
}

/// The places the server found for question `asked` about revision `revision` of the editor `serial`.
fn arrived(serial: EditorSerial, asked: u64, revision: Revision, found: &[Occurrence]) {
    let Some(view) = crate::host::find_editor(serial) else {
        return;
    };
    let now = view.document().revision();
    let places = places(view.document().text(), found);
    let previous = {
        let mut view_state = view.lsp().borrow_mut();
        let state = &mut view_state.occurrences;
        if !current(state, asked, revision, now) {
            return;
        }
        state.ticket = None;
        state.shown.replace(Shown { revision, places })
    };
    if let Some(previous) = previous {
        unmark(&*view, &previous);
    }
    if let Some(shown) = view.lsp().borrow().occurrences.shown.as_ref() {
        mark(&*view, shown);
    }
}

/// The tones of reads and writes: neutral and the accent colour behind the text, both stronger with increased contrast,
/// light enough that the text keeps its contrast (E66).
fn tones() -> (Retained<NSColor>, Retained<NSColor>) {
    let strong = objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let read = if strong {
        NSColor::tertiaryLabelColor().colorWithAlphaComponent(0.35)
    } else {
        NSColor::quaternaryLabelColor()
    };
    let write = NSColor::controlAccentColor().colorWithAlphaComponent(if strong { 0.38 } else { 0.24 });
    (read, write)
}

fn mark(view: &dyn Editor, shown: &Shown) {
    let (Some(layout), Some(content)) = (view.textLayoutManager(), view.textContentStorage()) else {
        return;
    };
    let length = view.storage().map_or(0, |s| s.length());
    let (read, write) = tones();
    let key = ide_ui_common::constant!(objc2_app_kit::NSBackgroundColorAttributeName);
    for (range, writes) in shown.places.iter().filter(|(range, _)| range.end <= length) {
        let Some(range) = crate::text_range(&content, range) else {
            continue;
        };
        let tone: Retained<AnyObject> = if *writes { write.clone() } else { read.clone() }.into();
        // SAFETY: The value of the background colour attribute is a colour.
        unsafe { layout.addRenderingAttribute_value_forTextRange(key, Some(&tone), &range) };
    }
}

fn unmark(view: &dyn Editor, shown: &Shown) {
    let (Some(layout), Some(content)) = (view.textLayoutManager(), view.textContentStorage()) else {
        return;
    };
    let length = view.storage().map_or(0, |s| s.length());
    let key = ide_ui_common::constant!(objc2_app_kit::NSBackgroundColorAttributeName);
    for (range, _) in &shown.places {
        let clipped = range.start.min(length)..range.end.min(length);
        if let Some(range) = crate::text_range(&content, &clipped).filter(|_| !clipped.is_empty()) {
            layout.removeRenderingAttribute_forTextRange(key, &range);
        }
    }
    view.paint_found();
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

#[cfg(test)]
mod tests {
    use ide_lsp::lsp_types::{Position, Range as LspRange};

    use super::*;

    fn at(line: u32, from: u32, to: u32, write: bool) -> Occurrence {
        Occurrence {
            range: LspRange::new(Position::new(line, from), Position::new(line, to)),
            write,
        }
    }

    #[test]
    fn places_are_sorted_without_empty_ones_or_repeats() {
        let text = ide_document::Text::new("let a = 1;\na = a + 2;\n");
        let found = [
            at(1, 4, 5, false),
            at(0, 4, 5, true),
            at(1, 0, 1, true),
            at(1, 4, 5, false),
            at(1, 7, 7, false),
        ];
        assert_eq!(places(&text, &found), [(4..5, true), (11..12, true), (15..16, false)]);
    }

    #[test]
    fn an_answer_counts_only_for_the_latest_question_about_the_same_text() {
        let document = ide_document::Document::untitled("x");
        let revision = document.revision();
        let state = State {
            asked: 3,
            ..State::default()
        };
        assert!(current(&state, 3, revision, revision));
        assert!(!current(&state, 2, revision, revision), "the caret moved since");
        let mut edited = ide_document::Document::untitled("x");
        edited
            .apply(ide_document::Edit {
                range_utf16: 0..0,
                text: "y".into(),
            })
            .unwrap();
        assert!(
            !current(&state, 3, revision, edited.revision()),
            "the text changed since"
        );
    }

    #[test]
    fn marks_stay_while_the_caret_is_on_one_of_them_in_the_same_text() {
        let revision = ide_document::Document::untitled("abc").revision();
        let shown = Shown {
            revision,
            places: vec![(4..7, false), (20..23, true)],
        };
        assert!(still_fits(&shown, revision, 4));
        assert!(still_fits(&shown, revision, 23));
        assert!(!still_fits(&shown, revision, 10));
    }
}
