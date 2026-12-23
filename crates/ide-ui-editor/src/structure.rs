//! The editor's own parse of its document by Tree-sitter (E233), for structure and not for colours: the folds where no
//! language server sent any, the selection grown and shrunk by syntax nodes, and the symbols where the server has
//! none. The parse runs on a worker after edits, one at a time; an answer the document has moved past only hands its
//! tree to the next parse.

use std::ops::Range;

use dispatch2::MainThreadBound;
use ide_document::Change;
use ide_lsp::lsp_types::SymbolKind;
use ide_syntax::{Answer, Grammar, Kind, ObjectKind, Syntax, TextObject};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSRange;

use crate::EditorTextView;
use crate::fold::Lines;
use crate::followers::{Follower, Turn};

/// The largest text parsed, in bytes: a larger one folds by indentation and takes its symbols from the server only, as
/// other editors turn their syntax features off for large files.
const LARGEST_PARSED: usize = 2 << 20;

/// An editor's parse, with its folds as the fold module reads them.
#[derive(Debug, Default)]
pub(crate) struct Parse {
    pub(crate) syntax: Syntax,
    /// The folds of the latest structure.
    folds: Option<Lines>,
}

/// The parse so far moves with the text.
pub(crate) const EDITED: Follower =
    Follower::each(ide_core::signpost::name!("edit: structure"), Turn::Track, edited).restarting(restart);

/// The text is parsed again on a worker.
pub(crate) const PARSE: Follower =
    Follower::once(ide_core::signpost::name!("edit: parse"), Turn::Schedule, |view, _| {
        schedule(view)
    });

pub(crate) fn edited(view: &EditorTextView, change: &Change) {
    view.ivars().parse.borrow_mut().syntax.edited(change);
}

/// The document's text was put back in the view as a whole: the parse starts anew.
pub(crate) fn restart(view: &EditorTextView) {
    {
        let mut parse = view.ivars().parse.borrow_mut();
        parse.syntax.restart();
        parse.folds = None;
    }
    discard(view);
    schedule(view);
}

/// Parses the document's current text on a worker, unless a parse runs, the structure is current or the language has
/// no grammar; a document whose language changed starts anew in its grammar.
pub(crate) fn schedule(view: &EditorTextView) {
    let job = {
        let document = view.document();
        let grammar = Grammar::of(document.language(), document.path())
            .filter(|_| document.text().rope().len_bytes() <= LARGEST_PARSED && !document.is_large());
        let mut parse = view.ivars().parse.borrow_mut();
        if parse.syntax.grammar() != grammar {
            parse.folds = None;
        }
        parse.syntax.set_grammar(grammar);
        parse.syntax.job(document.text(), document.revision())
    };
    discard(view);
    let Some(job) = job else { return };
    let target = MainThreadBound::new(Weak::from(view), view.mtm());
    let asked = ide_core::lane::WORK.ask(
        move || job.run(),
        move |answer| {
            crate::util::main_soon(move || {
                if let Some(view) = MainThreadMarker::new().and_then(|mtm| target.get(mtm).load()) {
                    answered(&view, answer);
                }
            });
        },
    );
    if asked.is_err() {
        view.ivars().parse.borrow_mut().syntax.refused();
    }
}

/// A parse came back, or ended in a panic with `None`.
fn answered(view: &EditorTextView, answer: Option<Answer>) {
    let Some(answer) = answer else {
        view.ivars().parse.borrow_mut().syntax.lost();
        discard(view);
        ide_core::diag::report("parsing a document", "the parse ended in a panic");
        return;
    };
    let current = view.document().revision();
    let taken = {
        let mut parse = view.ivars().parse.borrow_mut();
        let structure = parse
            .syntax
            .take(answer, current)
            .then(|| parse.syntax.structure())
            .flatten();
        structure.map(|structure| {
            let folds_moved = parse.syntax.folds_moved() || parse.folds.is_none();
            if folds_moved {
                parse.folds = Some(structure.folds.iter().map(|fold| (fold.start, fold.end)).collect());
            }
            (structure, folds_moved)
        })
    };
    discard(view);
    let Some((structure, folds_moved)) = taken else {
        schedule(view);
        return;
    };
    crate::vim::objects_found(view);
    // Typing moves the symbols shown along with the text, so a parse after it mostly finds them where they are.
    let symbols = structure
        .outline
        .iter()
        .map(|symbol| (&symbol.range, &symbol.head, symbol.name.as_str()));
    let outline_moved = crate::lsp::parsed_symbols_differ(view, symbols);
    if outline_moved {
        let crumbs = structure
            .outline
            .iter()
            .map(|symbol| (symbol.range.clone(), symbol.head.clone(), symbol.name.clone()))
            .collect();
        crate::lsp::take_parsed_symbols(view, crumbs);
    }
    // The gutter shows the folds and finds the blocks of Sticky Scroll again as it redraws.
    if folds_moved {
        crate::redraw_gutter(view);
    } else if outline_moved {
        crate::sticky::schedule(view, true);
    }
}

/// Drops what the parse let go of on a worker; a lane that takes no work leaves it to the main thread.
fn discard(view: &EditorTextView) {
    let discarded = view.ivars().parse.borrow_mut().syntax.discard();
    if !discarded.is_empty() {
        let _ = ide_core::lane::WORK.try_run(move || drop(discarded));
    }
}

/// The folds of the parse; `None` for a language without a grammar and until the first parse came back, which folds by
/// indentation.
pub(crate) fn folds(view: &EditorTextView) -> Option<Lines> {
    let parse = view.ivars().parse.borrow();
    parse.syntax.grammar()?;
    parse.folds.clone()
}

/// The symbols of the parse as the menu of the file's symbols lists them.
pub(crate) fn symbol_rows(view: &EditorTextView) -> Vec<ide_ui_lsp::SymbolRow> {
    let Some(structure) = view.ivars().parse.borrow().syntax.structure() else {
        return Vec::new();
    };
    structure
        .outline
        .iter()
        .map(|symbol| ide_ui_lsp::SymbolRow {
            depth: symbol.depth,
            kind: symbol_kind(symbol.kind),
            name: symbol.name.clone(),
            offset: symbol.head.start,
        })
        .collect()
}

/// The text objects of the parse as the Vim mode reads them (E373), if they belong to the document's current text.
pub(crate) fn vim_objects(view: &EditorTextView) -> Option<Vec<ide_vim::Object>> {
    let parse = view.ivars().parse.borrow();
    if !parse.syntax.is_current(view.document().revision()) {
        return None;
    }
    let structure = parse.syntax.structure()?;
    Some(structure.objects.iter().map(vim_object).collect())
}

fn vim_object(object: &TextObject) -> ide_vim::Object {
    ide_vim::Object {
        kind: match object.kind {
            ObjectKind::Function => ide_vim::ObjectKind::Function,
            ObjectKind::Class => ide_vim::ObjectKind::Class,
            ObjectKind::Comment => ide_vim::ObjectKind::Comment,
        },
        around: object.around.clone(),
        inner: object.inner.clone(),
    }
}

/// The name of the innermost symbol of the parse that the byte `at` lies in.
pub(crate) fn symbol_at(view: &EditorTextView, at: usize) -> Option<String> {
    let parse = view.ivars().parse.borrow();
    let structure = parse.syntax.structure()?;
    structure
        .outline
        .iter()
        .filter(|symbol| symbol.range.contains(&at))
        .max_by_key(|symbol| symbol.depth)
        .map(|symbol| symbol.name.clone())
}

pub(crate) fn has_symbols(view: &EditorTextView) -> bool {
    view.ivars()
        .parse
        .borrow()
        .syntax
        .structure()
        .is_some_and(|structure| !structure.outline.is_empty())
}

/// The language server's kind for `kind`.
fn symbol_kind(kind: Kind) -> SymbolKind {
    match kind {
        Kind::Function => SymbolKind::FUNCTION,
        Kind::Method => SymbolKind::METHOD,
        Kind::Class => SymbolKind::CLASS,
        Kind::Struct => SymbolKind::STRUCT,
        Kind::Enum => SymbolKind::ENUM,
        Kind::Trait | Kind::Interface => SymbolKind::INTERFACE,
        Kind::Impl => SymbolKind::OBJECT,
        Kind::Type => SymbolKind::TYPE_PARAMETER,
        Kind::Module => SymbolKind::MODULE,
        Kind::Const => SymbolKind::CONSTANT,
    }
}

/// Selects the syntax node around the selection, or beeps when there is none.
pub(crate) fn grow(view: &EditorTextView) {
    let selection = selected(view);
    let grown = {
        let document = view.document();
        view.ivars().parse.borrow_mut().syntax.grow(document.text(), selection)
    };
    select(view, grown);
}

/// Selects what the selection grew from, or beeps when it did not grow.
pub(crate) fn shrink(view: &EditorTextView) {
    let selection = selected(view);
    let shrunk = view.ivars().parse.borrow_mut().syntax.shrink(&selection);
    select(view, shrunk);
}

fn selected(view: &EditorTextView) -> Range<usize> {
    let range = view.selectedRange();
    range.location..range.location + range.length
}

fn select(view: &EditorTextView, range: Option<Range<usize>>) {
    match range {
        Some(range) => {
            let range = NSRange::new(range.start, range.len());
            view.setSelectedRange(range);
            view.scrollRangeToVisible(range);
        }
        None => objc2_app_kit::NSBeep(),
    }
}

/// Whether the menu command of `item` can run: growing and shrinking the selection need a grammar.
pub(crate) fn validate(view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    let action = item.action()?;
    (action == objc2::sel!(ideGrowSelection:) || action == objc2::sel!(ideShrinkSelection:))
        .then(|| view.ivars().parse.borrow().syntax.grammar().is_some())
}
