//! The editor as the language servers reach it (`crate::lsp::editor::Editor`), and their inlay hints as its insets.

use std::cell::{Ref, RefCell, RefMut};
use std::ops::{Deref, Range};
use std::path::PathBuf;
use std::rc::Rc;

use ide_document::{Change, Document};
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2_app_kit::{NSStackView, NSTextStorage, NSTextView};

use crate::insets::{self, Inset, Layer, Place};
use crate::lsp::ViewState;
use crate::lsp::editor::{Debugger, Editor, Hint, LensLine};
use crate::view::EditorTextView;
use ide_lsp::lsp_types::FormattingOptions;

/// `view` as a language server's editor that it holds on to.
pub fn lsp_editor(view: Retained<EditorTextView>) -> Box<dyn Editor> {
    Box::new(Held(view))
}

struct Held(Retained<EditorTextView>);

impl Deref for Held {
    type Target = NSTextView;

    fn deref(&self) -> &NSTextView {
        &self.0
    }
}

impl Editor for EditorTextView {
    fn serial(&self) -> ide_ui_common::text_view::EditorSerial {
        self.ivars().serial
    }

    fn lsp(&self) -> &RefCell<ViewState> {
        &self.ivars().lsp
    }

    fn document(&self) -> Ref<'_, Document> {
        EditorTextView::document(self)
    }

    fn document_mut(&self) -> RefMut<'_, Document> {
        EditorTextView::document_mut(self)
    }

    fn project_root(&self) -> Option<PathBuf> {
        self.workspace().and_then(|c| c.project_root())
    }

    fn workspace_id(&self) -> Option<ide_ui_common::workspace_host::WorkspaceId> {
        self.workspace().map(|c| c.id())
    }

    fn later(&self, selector: Sel, delay: f64) {
        EditorTextView::later(self, selector, delay);
    }

    fn storage(&self) -> Option<Retained<NSTextStorage>> {
        EditorTextView::storage(self)
    }

    fn apply_model_changes(&self, changes: &[Change]) {
        EditorTextView::apply_model_changes(self, changes);
    }

    fn select_places(&self, places: Vec<Range<usize>>) {
        crate::multi::place(self, places);
    }

    fn paint_found(&self) {
        EditorTextView::paint_found(self);
    }

    fn paint_under_server(&self, range: &Range<usize>) {
        crate::highlight::repaint(self, range);
    }

    fn redraw_text(&self, range: &Range<usize>) {
        crate::highlight::redraw_utf16(self, range);
    }

    fn redraw_gutter(&self) {
        crate::columns::redraw_gutter(self);
    }

    fn diagnostics_changed(&self) {
        crate::line_diagnostics::refresh(self);
    }

    fn redraw_minimap(&self) {
        for extra in self.parts().extras() {
            extra.recoloured(self);
        }
    }

    fn visible_utf16(&self) -> Range<usize> {
        crate::place::visible_utf16(self)
    }

    fn hidden_by_fold(&self, offset: usize) -> bool {
        crate::fold::hidden_by_fold(self, offset)
    }

    fn set_server_folds(&self, ranges: Option<Vec<(usize, usize)>>) {
        crate::fold::set_server_ranges(self, ranges);
    }

    fn parsed_symbols(&self) -> Vec<ide_ui_lsp::SymbolRow> {
        #[cfg(feature = "syntax")]
        return crate::structure::symbol_rows(self);
        #[cfg(not(feature = "syntax"))]
        Vec::new()
    }

    fn has_parsed_symbols(&self) -> bool {
        #[cfg(feature = "syntax")]
        return crate::structure::has_symbols(self);
        #[cfg(not(feature = "syntax"))]
        false
    }

    fn save_soon(&self) {
        crate::saving::save_soon(self, false);
    }

    fn hold_saves(&self, then: Box<dyn FnOnce() -> bool>) {
        crate::saving::hold(self, then);
    }

    fn release_saves(&self) {
        crate::saving::let_go(self);
    }

    fn path_changed(&self) {
        path_changed(self);
    }

    fn packages_changed(&self) {
        for extra in self.parts().extras() {
            extra.language_changed(self);
        }
    }

    fn formatting_options(&self) -> FormattingOptions {
        formatting_options(self)
    }

    fn follow_overlay(&self) {
        crate::overlay::follow(self);
    }

    fn status_items(&self, stack: &NSStackView) {
        crate::controls::status_items(objc2::MainThreadOnly::mtm(self), self, stack);
    }

    fn set_inlay_hints(&self, hints: Vec<Hint>, kept: Option<Range<usize>>) {
        let mut shown: Vec<Inset> = hints.into_iter().map(inset).collect();
        if let Some(kept) = kept {
            shown.extend(
                insets::of(self, Layer::Inlay)
                    .into_iter()
                    .filter(|old| !kept.contains(&old.at)),
            );
        }
        insets::set(self, Layer::Inlay, shown);
    }

    fn clear_inlay_hints(&self) {
        insets::clear(self, Layer::Inlay);
    }

    fn set_code_lenses(&self, lines: Vec<LensLine>) {
        crate::lenses::set(self, lines);
    }

    fn debugger(&self) -> &dyn Debugger {
        self
    }
}

impl Debugger for EditorTextView {
    fn is_paused(&self) -> bool {
        crate::host::tools().is_paused(self)
    }

    fn hover(&self, index: usize) -> bool {
        crate::host::tools().hover(self, index)
    }
}

/// What one hint shows, says on hover and does on a click.
fn inset(hint: Hint) -> Inset {
    let mut inset = Inset::new(hint.at, hint.text, Place::Inline);
    inset.tooltip = hint.tooltip;
    inset.pad_left = hint.pad_left;
    inset.pad_right = hint.pad_right;
    if let Some((path, range)) = hint.target {
        inset.action = Some(Rc::new(move |view: &EditorTextView| {
            if let Some(window) = Editor::workspace_id(view) {
                crate::lsp::open_at(window, &path, range);
            }
        }));
    }
    inset
}

impl Editor for Held {
    fn serial(&self) -> ide_ui_common::text_view::EditorSerial {
        Editor::serial(&*self.0)
    }

    fn lsp(&self) -> &RefCell<ViewState> {
        Editor::lsp(&*self.0)
    }

    fn document(&self) -> Ref<'_, Document> {
        self.0.document()
    }

    fn document_mut(&self) -> RefMut<'_, Document> {
        self.0.document_mut()
    }

    fn project_root(&self) -> Option<PathBuf> {
        Editor::project_root(&*self.0)
    }

    fn workspace_id(&self) -> Option<ide_ui_common::workspace_host::WorkspaceId> {
        Editor::workspace_id(&*self.0)
    }

    fn later(&self, selector: Sel, delay: f64) {
        self.0.later(selector, delay);
    }

    fn storage(&self) -> Option<Retained<NSTextStorage>> {
        self.0.storage()
    }

    fn apply_model_changes(&self, changes: &[Change]) {
        self.0.apply_model_changes(changes);
    }

    fn select_places(&self, places: Vec<Range<usize>>) {
        Editor::select_places(&*self.0, places);
    }

    fn paint_found(&self) {
        self.0.paint_found();
    }

    fn paint_under_server(&self, range: &Range<usize>) {
        Editor::paint_under_server(&*self.0, range);
    }

    fn redraw_text(&self, range: &Range<usize>) {
        Editor::redraw_text(&*self.0, range);
    }

    fn redraw_gutter(&self) {
        Editor::redraw_gutter(&*self.0);
    }

    fn diagnostics_changed(&self) {
        Editor::diagnostics_changed(&*self.0);
    }

    fn redraw_minimap(&self) {
        Editor::redraw_minimap(&*self.0);
    }

    fn visible_utf16(&self) -> Range<usize> {
        Editor::visible_utf16(&*self.0)
    }

    fn hidden_by_fold(&self, offset: usize) -> bool {
        Editor::hidden_by_fold(&*self.0, offset)
    }

    fn set_server_folds(&self, ranges: Option<Vec<(usize, usize)>>) {
        Editor::set_server_folds(&*self.0, ranges);
    }

    fn parsed_symbols(&self) -> Vec<ide_ui_lsp::SymbolRow> {
        Editor::parsed_symbols(&*self.0)
    }

    fn has_parsed_symbols(&self) -> bool {
        Editor::has_parsed_symbols(&*self.0)
    }

    fn save_soon(&self) {
        Editor::save_soon(&*self.0);
    }

    fn hold_saves(&self, then: Box<dyn FnOnce() -> bool>) {
        Editor::hold_saves(&*self.0, then);
    }

    fn release_saves(&self) {
        Editor::release_saves(&*self.0);
    }

    fn path_changed(&self) {
        Editor::path_changed(&*self.0);
    }

    fn packages_changed(&self) {
        Editor::packages_changed(&*self.0);
    }

    fn formatting_options(&self) -> FormattingOptions {
        Editor::formatting_options(&*self.0)
    }

    fn follow_overlay(&self) {
        Editor::follow_overlay(&*self.0);
    }

    fn status_items(&self, stack: &NSStackView) {
        Editor::status_items(&*self.0, stack);
    }

    fn set_inlay_hints(&self, hints: Vec<Hint>, kept: Option<Range<usize>>) {
        Editor::set_inlay_hints(&*self.0, hints, kept);
    }

    fn clear_inlay_hints(&self) {
        Editor::clear_inlay_hints(&*self.0);
    }

    fn set_code_lenses(&self, lines: Vec<LensLine>) {
        Editor::set_code_lenses(&*self.0, lines);
    }

    fn debugger(&self) -> &dyn Debugger {
        Editor::debugger(&*self.0)
    }
}

/// The file of `view` got a new name, as a server's rename of a file did: the tab follows.
pub(crate) fn path_changed(view: &EditorTextView) {
    use ide_ui_common::workspace_host::Tabs as _;
    if let (Some(path), Some(workspace), Some(tab)) = (
        view.document().path().map(std::path::Path::to_path_buf),
        view.workspace(),
        view.ivars().tab.get(),
    ) {
        workspace.set_tab_title(tab, &crate::editors::tab_title(&path));
        workspace.rekey_tab(tab, Some(crate::editors::tab_key(&path)));
    }
    for extra in view.parts().extras() {
        extra.opened(view);
        extra.language_changed(view);
    }
    crate::changes::reload(view, true);
}

/// The tab size and whether `view` indents with spaces, for a language server's formatting, which keeps the final
/// newline where the file has one.
pub(crate) fn formatting_options(view: &EditorTextView) -> ide_lsp::lsp_types::FormattingOptions {
    let (tab_size, insert_spaces) = crate::indent::formatting(view);
    let text = view.document();
    let len = text.text().rope().len_bytes();
    let final_newline = len > 0 && text.text().has_at(len - 1..len, "\n");
    formatting(tab_size, insert_spaces, final_newline)
}

/// Formatting options that ask to keep a `final_newline`, which servers such as the JSON one drop unless asked.
fn formatting(tab_size: u32, insert_spaces: bool, final_newline: bool) -> ide_lsp::lsp_types::FormattingOptions {
    ide_lsp::lsp_types::FormattingOptions {
        tab_size,
        insert_spaces,
        insert_final_newline: final_newline.then_some(true),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formatting_keeps_a_final_newline_only_where_the_file_has_one() {
        assert_eq!(super::formatting(4, true, true).insert_final_newline, Some(true));
        assert_eq!(super::formatting(4, true, false).insert_final_newline, None);
    }
}
