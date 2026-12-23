//! The language servers of the editor, from `ide-ui-lsp`, and what the editor asks of them beyond it.

pub(crate) use ide_ui_lsp::*;

/// The status bar below an editor, the servers' own.
pub(crate) mod status {
    pub(crate) use ide_ui_lsp::status::*;
    use objc2_app_kit::NSView;

    /// Holds `bar` at its height.
    pub(crate) fn hold_height(bar: &NSView) {
        bar.heightAnchor().constraintEqualToConstant(HEIGHT).setActive(true);
    }
}
