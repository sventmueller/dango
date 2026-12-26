//! The structure the server sees in a document: the symbols around the cursor, shown as breadcrumbs in the status bar,
//! and the ranges that fold.

use std::ops::Range;

use ide_document::Change;
use ide_lsp::Server;
use ide_lsp::lsp_types::{DocumentSymbol, Uri};
use objc2::sel;

use crate::editor::Editor;
use crate::held::marks::follow;
use crate::held::outline::Crumb;
use crate::host as editor;
use crate::servers::was_sent;
use crate::state::ViewState;
use ide_ui_common::util::main_soon;

/// The symbols as a list in which every symbol follows the one it is inside.
fn flatten(view: &dyn Editor, symbols: &[DocumentSymbol], out: &mut Vec<Crumb>) {
    for symbol in symbols {
        let range = ide_lsp::offsets::range(view.document().text(), symbol.range);
        let head = ide_lsp::offsets::range(view.document().text(), symbol.selection_range);
        out.push(Crumb {
            range,
            head,
            name: symbol.name.clone(),
        });
        if let Some(children) = &symbol.children {
            flatten(view, children, out);
        }
    }
}

/// Asks the server for the document's symbols and folding ranges.
pub(crate) fn refresh(view: &dyn Editor, server: &Server, uri: &Uri) {
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    let sent = server.document_symbols(uri, move |answer| {
        let Ok(symbols) = answer else { return };
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            if view.document().revision() != revision {
                return;
            }
            if symbols.is_empty() && !view.lsp().borrow().server_crumbs {
                return;
            }
            let mut crumbs = vec![];
            flatten(&*view, &symbols, &mut crumbs);
            let mut state = view.lsp().borrow_mut();
            state.server_crumbs = !crumbs.is_empty();
            state.crumbs = crumbs.into();
            drop(state);
            crate::status::refresh(&*view);
            view.redraw_gutter();
        });
    });
    was_sent("asking for the symbols of a document", sent);
    let started = server.folding_ranges(uri, move |answer| {
        let Ok(ranges) = answer else { return };
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            if view.document().revision() != revision {
                return;
            }
            let lines = ranges
                .iter()
                .filter_map(|r| Some((usize::try_from(r.start_line).ok()?, usize::try_from(r.end_line).ok()?)))
                .collect();
            view.set_server_folds(Some(lines));
        });
    });
    if started.is_err() {
        view.set_server_folds(None);
    }
}

/// Takes the symbols of the editor's own parse, each as its range, the range of its name and its name in UTF-16
/// code units, in place of the server's while the server sent none; the breadcrumbs and Sticky Scroll show them.
pub fn take_parsed(view: &dyn Editor, symbols: Vec<(Range<usize>, Range<usize>, String)>) {
    {
        let mut state = view.lsp().borrow_mut();
        if state.server_crumbs {
            return;
        }
        state.crumbs = symbols
            .into_iter()
            .map(|(range, head, name)| Crumb { range, head, name })
            .collect::<Vec<_>>()
            .into();
    }
    view.later(sel!(ideBreadcrumbs), 0.0);
}

/// Whether symbols of the editor's own parse, as [`take_parsed`] takes them, would change the symbols shown: not while
/// the server's show, nor when they are those shown, which the edits since moved along with the text.
pub fn parsed_differ<'a>(
    view: &dyn Editor,
    mut symbols: impl ExactSizeIterator<Item = (&'a Range<usize>, &'a Range<usize>, &'a str)>,
) -> bool {
    let state = view.lsp().borrow();
    if state.server_crumbs {
        return false;
    }
    symbols.len() != state.crumbs.len()
        || !state
            .crumbs
            .iter()
            .zip(&mut symbols)
            .all(|(crumb, (range, head, name))| {
                crumb.range() == *range && crumb.at(&crumb.item.head) == *head && crumb.item.name == name
            })
}

/// Keeps the symbols on their text while it changes, until the server sends new ones.
pub(crate) fn shift(state: &mut ViewState, change: &Change) {
    state.crumbs.shift(change, |crumb| {
        follow(&mut crumb.range, change);
        follow(&mut crumb.head, change);
        true
    });
}

/// The cursor moved: the breadcrumbs follow once it rests.
pub(crate) fn selection_moved(view: &dyn Editor) {
    if !view.lsp().borrow().crumbs.is_empty() {
        view.later(sel!(ideBreadcrumbs), 0.05);
    }
}

/// The symbols of the document as the line of each name and the line its range ends on, in UTF-16 offsets turned into
/// lines; `None` while the server sent none.
pub fn scopes(view: &dyn Editor) -> Option<Vec<(usize, usize)>> {
    let state = view.lsp().borrow();
    if state.crumbs.is_empty() {
        return None;
    }
    let document = view.document();
    let text = document.text();
    let line = |offset: usize| {
        text.utf16_to_byte(offset.min(text.len_utf16()))
            .ok()
            .map(|b| text.line_of(b))
    };
    Some(
        state
            .crumbs
            .iter()
            .filter_map(|c| Some((line(c.at(&c.item.head).start)?, line(c.range().end)?)))
            .collect(),
    )
}

#[cfg(test)]
mod tests;
