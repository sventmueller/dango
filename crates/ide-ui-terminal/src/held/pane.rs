//! The column of a session's pane.

use std::cell::OnceCell;

use objc2::rc::Weak;
use objc2_app_kit::NSStackView;

#[derive(Default)]
pub(crate) struct Pane {
    /// Held weakly, as the column holds the view.
    pub(crate) column: OnceCell<Weak<NSStackView>>,
}
