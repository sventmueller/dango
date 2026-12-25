//! The colours of a document whose language comes from an installed package (E554): asked for when the document gets
//! its name or the packages change, moved along with each edit, and replaced as the package's grammar answers.

use std::ops::Range;
use std::sync::{Arc, Mutex};

use dispatch2::MainThreadBound;
use ide_core::sync::LockRepairing;
use ide_document::{Change, Revision, Text};
use ide_syntax::GivenLines;
use ide_ui_common::paint::Code;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};

use crate::answers::on_main;
use crate::held::structure::{Latest, Packaged};
use crate::view::EditorTextView;

/// Finds out which package colours the document of `view` now, and starts anew when it is another one.
pub(crate) fn follow(view: &EditorTextView) {
    let has_grammar = view.ivars().parse.borrow().syntax.grammar().is_some();
    let found = ide_ui_lsp::package_colours(view, has_grammar);
    let number = {
        let mut parse = view.ivars().parse.borrow_mut();
        if parse.packaged.key.as_ref() == found.as_ref().map(ide_ui_lsp::PackageColours::key) {
            return;
        }
        parse.packaged = Packaged {
            key: found.as_ref().map(|found| found.key().clone()),
            number: parse.packaged.number + 1,
            ..Default::default()
        };
        parse.packaged.number
    };
    crate::highlight::recolor_all(view);
    let Some(found) = found else { return };
    let target = Arc::new(MainThreadBound::new(Weak::from(view), view.mtm()));
    ide_core::thread::detach_or_run("extension-grammar", move || {
        if let Some(grammar) = found.load() {
            on_main(target, move |view| open(view, number, grammar));
        }
    });
}

/// The grammar asked for as `number` is there.
fn open(view: &EditorTextView, number: u64, grammar: ide_ui_lsp::ReadyGrammar) {
    if view.ivars().parse.borrow().packaged.number != number {
        return;
    }
    let visible = visible(view);
    let document = view.document();
    let latest: Latest = Arc::new(Mutex::new(Some((document.revision(), document.text().clone()))));
    let target = Arc::new(MainThreadBound::new(Weak::from(view), view.mtm()));
    let known = latest.clone();
    let colouring = grammar.open(document.text(), document.revision(), visible, move |colours| {
        let text = known
            .lock_or_reset("the text an extension colours")
            .as_ref()
            .filter(|(revision, _)| *revision == colours.revision)
            .map(|(_, text)| text.clone());
        let Some(text) = text else { return };
        let codes: Vec<Option<Code>> = colours.captures.iter().map(|name| Code::of_capture(name)).collect();
        let spans = colours.spans.iter().filter_map(|span| {
            let code = codes.get(span.capture as usize).copied().flatten()?;
            Some((span.start as usize..span.end as usize, code))
        });
        let embedded = colours.embedded.iter();
        let embedded = embedded.map(|one| (one.start as usize..one.end as usize, one.language.as_str()));
        let lines = GivenLines::new(&text, &colours.range, spans, embedded);
        let revision = colours.revision;
        on_main(target.clone(), move |view| take(view, number, revision, lines));
    });
    let packaged = &mut view.ivars().parse.borrow_mut().packaged;
    packaged.latest = latest;
    packaged.colouring = Some(colouring);
}

/// The colours `lines` came for the document at `revision`.
fn take(view: &EditorTextView, number: u64, revision: Revision, lines: GivenLines) {
    if view.document().revision() != revision {
        return;
    }
    let changed = {
        let packaged = &mut view.ivars().parse.borrow_mut().packaged;
        if packaged.number != number {
            return;
        }
        packaged.colours.take(lines)
    };
    view.parts().recoloured(view, &changed);
}

/// The colours move along with `change`; the grammar hears of it with the others of the same edit in [`tell`].
pub(crate) fn edited(view: &EditorTextView, change: &Change) {
    let packaged = &mut view.ivars().parse.borrow_mut().packaged;
    if packaged.key.is_none() {
        return;
    }
    packaged.colours.edited(change);
    if packaged.colouring.is_some() {
        packaged.edits.push(change.clone());
    }
}

/// Tells the grammar what was edited, once the document holds all of it.
pub(crate) fn tell(view: &EditorTextView) {
    if view.ivars().parse.borrow().packaged.edits.is_empty() {
        return;
    }
    let visible = visible(view);
    let document = view.document();
    let packaged = &mut view.ivars().parse.borrow_mut().packaged;
    let edits = std::mem::take(&mut packaged.edits);
    let Some(colouring) = &packaged.colouring else { return };
    *packaged.latest.lock_or_reset("the text an extension colours") =
        Some((document.revision(), document.text().clone()));
    colouring.edited(&edits, document.text(), visible);
}

/// The text was put back as a whole: the colours start anew.
pub(crate) fn restart(view: &EditorTextView) {
    {
        let packaged = &mut view.ivars().parse.borrow_mut().packaged;
        *packaged = Packaged {
            number: packaged.number + 1,
            ..Default::default()
        };
    }
    follow(view);
}

/// Has lines that came on screen without colours coloured first.
pub(crate) fn laid_out(view: &EditorTextView) {
    if view.ivars().parse.borrow().packaged.colouring.is_none() {
        return;
    }
    let lines = crate::highlight::lines_seen(view);
    let parse = view.ivars().parse.borrow();
    let is_bare = |line: usize| parse.packaged.colours.line(line).is_none();
    if (is_bare(lines.start) || is_bare(lines.end.saturating_sub(1)))
        && let Some(colouring) = &parse.packaged.colouring
    {
        colouring.visible(bytes(view.document().text(), &lines));
    }
}

fn visible(view: &EditorTextView) -> Range<usize> {
    let lines = crate::highlight::lines_seen(view);
    bytes(view.document().text(), &lines)
}

/// The bytes of `lines` of `text`.
fn bytes(text: &Text, lines: &Range<usize>) -> Range<usize> {
    let start = text.line_content(lines.start).map_or(0, |content| content.start);
    let end = text
        .line_content(lines.end.saturating_sub(1))
        .map_or(start, |content| content.end);
    start..end.max(start)
}
