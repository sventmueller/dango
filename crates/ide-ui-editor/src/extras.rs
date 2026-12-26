//! The parts an app leaves out with their features, and which of what the rest of the editor tells and asks through
//! [`Extra`] concerns each of them.

use std::collections::BTreeMap;
use std::rc::Rc;

#[cfg(any(feature = "blame", feature = "minimap", feature = "sticky"))]
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::runtime::Sel;
#[cfg(any(feature = "blame", feature = "minimap", feature = "sticky"))]
use objc2_app_kit::NSScrollView;
use objc2_app_kit::{NSColor, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSRect};

use crate::held::writes::Manner;
use crate::util::step;
use crate::view::{EditorTextView, Extra, LineDots, State};

/// The parts the app's features built in, in the order they hear and are asked.
pub(crate) const EXTRAS: &[&dyn Extra] = &[
    &Insets,
    #[cfg(feature = "syntax")]
    &Structure,
    #[cfg(feature = "blame")]
    &Blame,
    #[cfg(feature = "minimap")]
    &Minimap,
    #[cfg(feature = "sticky")]
    &Sticky,
    &Servers,
    #[cfg(feature = "rewrite")]
    &Rewrite,
    #[cfg(feature = "prediction")]
    &Prediction,
    &LineDiagnostics,
];

/// Text shown that is not in the file.
struct Insets;

impl Extra for Insets {
    fn font_changed(&self, view: &EditorTextView) {
        crate::insets::renew(view);
        crate::lenses::renew(view);
    }

    fn selection_moved(&self, view: &EditorTextView) {
        step(ide_core::signpost::name!("selection: typing insets"), || {
            crate::insets::strip_typing(view)
        });
    }

    fn draw(&self, view: &EditorTextView, dirty: NSRect) {
        crate::insets::draw(view, dirty);
    }

    fn hits(&self, view: &EditorTextView, point: NSPoint) -> bool {
        crate::insets::hits(view, point)
    }

    fn click(&self, view: &EditorTextView, point: NSPoint) {
        crate::insets::click(view, point);
    }

    fn tooltip(&self, view: &EditorTextView, point: NSPoint) -> Option<String> {
        crate::insets::tooltip(view, point)
    }

    fn offers(&self, view: &EditorTextView) -> Vec<(NSRect, bool, bool)> {
        crate::insets::offers(view)
    }
}

/// Tree-sitter's parse.
#[cfg(feature = "syntax")]
struct Structure;

#[cfg(feature = "syntax")]
impl Extra for Structure {
    fn language_changed(&self, view: &EditorTextView) {
        crate::structure::follow_language(view);
    }

    fn laid_out(&self, view: &EditorTextView, _moved: bool) {
        crate::structure::laid_out(view);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::structure::validate(view, item)
    }
}

/// Who changed which line last.
#[cfg(feature = "blame")]
struct Blame;

#[cfg(feature = "blame")]
impl Extra for Blame {
    fn left_column(&self, scroll: &NSScrollView, view: &EditorTextView) -> Option<Retained<NSView>> {
        Some(crate::blame_column::column(view.mtm(), scroll, view))
    }

    fn font_changed(&self, view: &EditorTextView) {
        crate::blame_column::fit(view);
    }

    fn selection_settled(&self, view: &EditorTextView) {
        step(ide_core::signpost::name!("selection: blame"), || {
            crate::blame::cursor_moved(view)
        });
    }

    fn scrolled(&self, view: &EditorTextView) {
        crate::blame_column::redraw(view);
    }

    fn laid_out(&self, view: &EditorTextView, moved: bool) {
        if moved {
            crate::blame_column::redraw(view);
        }
    }

    fn setting(&self) -> Option<&'static str> {
        Some(crate::keys::BLAME_AT_LINE_END.declared().name)
    }

    fn forget(&self, cx: &State) {
        crate::blame::forget(cx);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::blame::validate(view, item)
    }

    fn context_items(&self, view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
        crate::blame::context_items(view)
    }
}

/// The overview of the text at the editor's edge.
#[cfg(feature = "minimap")]
struct Minimap;

#[cfg(feature = "minimap")]
impl Extra for Minimap {
    fn right_column(&self, scroll: &NSScrollView, view: &EditorTextView) -> Option<Retained<NSView>> {
        Some(crate::minimap::column(view.mtm(), scroll, view))
    }

    fn scrolled(&self, view: &EditorTextView) {
        crate::minimap::redraw(view);
    }

    fn redraw_columns(&self, view: &EditorTextView) {
        crate::minimap::redraw(view);
    }

    fn recoloured(&self, view: &EditorTextView) {
        crate::minimap::redraw(view);
    }

    fn setting(&self) -> Option<&'static str> {
        Some(crate::keys::MINIMAP.declared().name)
    }

    fn forget(&self, cx: &State) {
        crate::minimap::forget(cx);
    }

    fn settings_changed(&self, view: &EditorTextView) {
        crate::minimap::follow_setting(view.cx(), view);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::minimap::validate(view.cx(), item)
    }
}

/// The lines of the enclosing blocks that stay at the top.
#[cfg(feature = "sticky")]
struct Sticky;

#[cfg(feature = "sticky")]
impl Extra for Sticky {
    fn top_lines(&self, scroll: &NSScrollView, view: &EditorTextView) -> Option<Retained<NSView>> {
        Some(crate::sticky::attach(view.mtm(), scroll, view))
    }

    fn scrolled(&self, view: &EditorTextView) {
        crate::sticky::scrolled(view);
    }

    fn redraw_columns(&self, view: &EditorTextView) {
        crate::sticky::refresh(view);
    }

    #[cfg(feature = "syntax")]
    fn outline_moved(&self, view: &EditorTextView) {
        crate::sticky::schedule(view, true);
    }

    fn setting(&self) -> Option<&'static str> {
        Some(crate::keys::STICKY_SCROLL_LINES.declared().name)
    }

    fn forget(&self, cx: &State) {
        crate::sticky::forget(cx);
    }

    fn settings_changed(&self, view: &EditorTextView) {
        crate::sticky::refresh(view);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::sticky::validate(view.cx(), item)
    }
}

/// The language servers.
struct Servers;

impl Extra for Servers {
    fn opened(&self, view: &EditorTextView) {
        crate::lsp::opened(view);
    }

    fn saved(&self, view: &EditorTextView, manner: Manner) {
        if manner == Manner::Pause {
            crate::lsp::saved_unchecked(view);
        } else {
            crate::lsp::saved(view);
        }
    }

    fn command(&self, view: &EditorTextView, command: Sel) -> bool {
        crate::lsp::command(view, command)
    }

    fn selection_settled(&self, view: &EditorTextView) {
        step(ide_core::signpost::name!("selection: language server"), || {
            crate::lsp::selection_moved(view)
        });
    }

    fn scrolled(&self, view: &EditorTextView) {
        crate::lsp::scrolled(view);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::lsp::inlay::validate(view, item).or_else(|| crate::lsp::validate(view, item.action()))
    }

    fn line_dots(&self, view: &EditorTextView) -> Option<Rc<dyn LineDots>> {
        Some(crate::lsp::line_marks(view))
    }

    fn bulb_line(&self, view: &EditorTextView) -> Option<usize> {
        crate::lsp::bulb_line(view)
    }

    fn place_bulb(&self, view: &EditorTextView, gutter: &NSView, row: Option<NSRect>) {
        crate::lsp::place_bulb(view, gutter, row);
    }
}

impl LineDots for BTreeMap<usize, (crate::lsp::Severity, String)> {
    fn at(&self, line: usize) -> Option<(Retained<NSColor>, &str)> {
        self.get(&line)
            .map(|(severity, message)| (severity.color(), message.as_str()))
    }
}

/// The rewriting of the selection with a model.
#[cfg(feature = "rewrite")]
struct Rewrite;

#[cfg(feature = "rewrite")]
impl Extra for Rewrite {
    fn font_changed(&self, view: &EditorTextView) {
        crate::rewrite::font_changed(view);
    }

    fn command(&self, view: &EditorTextView, command: Sel) -> bool {
        crate::rewrite::command(view, command)
    }

    fn scrolled(&self, view: &EditorTextView) {
        crate::rewrite::scrolled(view);
    }

    fn laid_out(&self, view: &EditorTextView, _moved: bool) {
        crate::rewrite::follow_soon(view);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::rewrite::validate(view, item)
    }
}

/// Edit prediction.
#[cfg(feature = "prediction")]
struct Prediction;

#[cfg(feature = "prediction")]
impl Extra for Prediction {
    fn command(&self, view: &EditorTextView, command: Sel) -> bool {
        crate::predict::command(view, command)
    }

    fn selection_moved(&self, view: &EditorTextView) {
        step(ide_core::signpost::name!("selection: prediction"), || {
            crate::predict::moved(view)
        });
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::predict::validate(view.cx(), view, item)
    }
}

/// The diagnostics at the end of their lines.
struct LineDiagnostics;

impl Extra for LineDiagnostics {
    fn setting(&self) -> Option<&'static str> {
        Some(crate::keys::DIAGNOSTICS_AT_LINE_END.declared().name)
    }

    fn forget(&self, cx: &State) {
        crate::line_diagnostics::forget(cx);
    }

    fn settings_changed(&self, view: &EditorTextView) {
        crate::line_diagnostics::refresh(view);
    }

    fn validate(&self, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
        crate::line_diagnostics::validate(view.cx(), item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setting_switches_one_part() {
        let named: Vec<_> = EXTRAS.iter().filter_map(|extra| extra.setting()).collect();
        assert!(named.contains(&crate::keys::DIAGNOSTICS_AT_LINE_END.declared().name));
        for (at, name) in named.iter().enumerate() {
            assert!(!named[at + 1..].contains(name), "{name} switches two parts");
        }
    }
}
