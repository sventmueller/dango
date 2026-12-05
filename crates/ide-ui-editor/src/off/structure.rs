//! The editor without Tree-sitter's parse: folds come from the language server or the indentation.

use ide_document::Change;
use objc2_app_kit::NSMenuItem;

use crate::EditorTextView;
use crate::fold::Lines;

pub(crate) fn edited(_view: &EditorTextView, _change: &Change) {}

pub(crate) fn restart(_view: &EditorTextView) {}

pub(crate) fn schedule(_view: &EditorTextView) {}

pub(crate) fn folds(_view: &EditorTextView) -> Option<Lines> {
    None
}

#[cfg(feature = "lsp")]
pub(crate) fn symbol_rows(_view: &EditorTextView) -> Vec<ide_ui_lsp::SymbolRow> {
    Vec::new()
}

#[cfg(feature = "lsp")]
pub(crate) fn has_symbols(_view: &EditorTextView) -> bool {
    false
}

pub(crate) fn grow(_view: &EditorTextView) {
    objc2_app_kit::NSBeep();
}

pub(crate) fn shrink(_view: &EditorTextView) {
    objc2_app_kit::NSBeep();
}

pub(crate) fn validate(_view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    let action = item.action()?;
    (action == objc2::sel!(ideGrowSelection:) || action == objc2::sel!(ideShrinkSelection:)).then_some(false)
}
