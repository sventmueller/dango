//! The editor's own parse of its document by Tree-sitter (E233): the folds where no language server sent any, the
//! selection grown and shrunk by syntax nodes, the symbols where the server has none, and under a theme the colours of
//! the code (E552). The parse runs on a worker after edits, one at a time; an answer the document has moved past only
//! hands its tree to the next parse. The colours of the lines on screen come before the rest of a parse's answer, those
//! of the other lines after it, some at a time.

use std::ops::Range;
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_document::Change;
use ide_lsp::lsp_types::SymbolKind;
use ide_syntax::{Answer, Grammar, Kind, ObjectKind, Painted, TextObject};
use ide_ui_common::theme;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSRange;

use crate::answers::on_main;
use crate::followers::Turn;
use crate::held::folds::Lines;
use crate::view::{EditorTextView, Follower};

/// The largest text parsed, in bytes: a larger one folds by indentation and takes its symbols from the server only, as
/// other editors turn their syntax features off for large files.
const LARGEST_PARSED: usize = 2 << 20;

/// The parse so far moves with the text.
pub(crate) const EDITED: Follower =
    Follower::each(ide_core::signpost::name!("edit: structure"), Turn::Track, edited).restarting(restart);

/// The text is parsed again on a worker.
pub(crate) const PARSE: Follower =
    Follower::once(ide_core::signpost::name!("edit: parse"), Turn::Schedule, |view, _| {
        schedule(view);
        crate::package_colours::tell(view);
    });

pub(crate) fn edited(view: &EditorTextView, change: &Change) {
    view.ivars().parse.borrow_mut().syntax.edited(change);
    crate::package_colours::edited(view, change);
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
    crate::package_colours::restart(view);
}

/// The document of `view` has a name, a new one, or the installed packages changed: it is parsed or coloured in the
/// language it is in now.
pub(crate) fn follow_language(view: &EditorTextView) {
    schedule(view);
    crate::package_colours::follow(view);
}

/// TextKit laid out the lines on screen of `view`.
pub(crate) fn laid_out(view: &EditorTextView) {
    crate::package_colours::laid_out(view);
}

/// Parses the document's current text on a worker, unless a parse runs, the structure is current or the language has
/// no grammar; a document whose language changed starts anew in its grammar.
pub(crate) fn schedule(view: &EditorTextView) {
    let visible = crate::highlight::lines_seen(view);
    let job = {
        let document = view.document();
        let grammar = Some(())
            .filter(|()| document.text().rope().len_bytes() <= LARGEST_PARSED && !document.is_large())
            .and_then(|()| Grammar::of(document.language(), document.path(), document.text()));
        let mut parse = view.ivars().parse.borrow_mut();
        if parse.syntax.grammar() != grammar {
            parse.folds = None;
        }
        parse.syntax.set_grammar(grammar);
        parse.syntax.set_coloured(shows_colours(&document));
        parse.syntax.job(document.text(), document.revision())
    };
    discard(view);
    let Some(job) = job.map(|job| job.showing(visible)) else {
        colour_more(view);
        return;
    };
    let target = Arc::new(MainThreadBound::new(Weak::from(view), view.mtm()));
    let first = target.clone();
    let asked = ide_core::lane::WORK.ask(
        move || job.run_painting(|colours| on_main(first, move |view| painted(view, Some(colours)))),
        move |answer| on_main(target, move |view| answered(view, answer)),
    );
    if asked.is_err() {
        view.ivars().parse.borrow_mut().syntax.refused();
    }
}

/// Whether `document` shows the grammar's colours: under a theme, and in a language Splat's lexer does not know, which
/// would have none.
fn shows_colours(document: &ide_document::Document) -> bool {
    theme::current().is_some() || document.language().is_none()
}

/// Colours further lines on a worker, those on screen first, until every line has its colours.
fn colour_more(view: &EditorTextView) {
    let visible = crate::highlight::lines_seen(view);
    let job = {
        let document = view.document();
        view.ivars()
            .parse
            .borrow_mut()
            .syntax
            .paint(document.text(), document.revision(), &visible)
    };
    let Some(job) = job else { return };
    let target = Arc::new(MainThreadBound::new(Weak::from(view), view.mtm()));
    let asked = ide_core::lane::WORK.ask(
        move || job.run(),
        move |colours| {
            on_main(target, move |view| {
                painted(view, colours);
                colour_more(view);
            });
        },
    );
    if asked.is_err() {
        view.ivars().parse.borrow_mut().syntax.paint_refused();
    }
}

/// Colours came back, or their colouring ended in a panic with `None`.
fn painted(view: &EditorTextView, colours: Option<Painted>) {
    let changed = {
        let document = view.document();
        let mut parse = view.ivars().parse.borrow_mut();
        match colours {
            Some(colours) => parse.syntax.take_painted(colours, document.text(), document.revision()),
            None => {
                parse.syntax.lost();
                ide_core::diag::report("colouring a document", "the colouring ended in a panic");
                Vec::new()
            }
        }
    };
    discard(view);
    view.parts().recoloured(view, &changed);
}

/// Colours `view` anew whenever the theme changes, as the grammar's colours show only under one.
pub(crate) fn follow_theme(view: &EditorTextView) {
    let editor = Weak::from(view);
    let watch = theme::on_change(view.mtm(), move || {
        if let Some(editor) = editor.load() {
            schedule(&editor);
            crate::highlight::recolor_all(&editor);
        }
    });
    view.ivars().watches.borrow_mut().push(watch);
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
    view.parts().objects_found(view);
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
        view.parts().outline_moved(view);
    }
    colour_more(view);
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
        Kind::Section => SymbolKind::STRING,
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
