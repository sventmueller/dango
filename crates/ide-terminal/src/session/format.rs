//! The selection with its colours and type styles (F114), for a copy that keeps the formatting.

use ide_core::LockIgnoringPoison;

use super::Session;
use crate::styled::StyledText;

impl Session {
    /// The selected text with its colours and type styles; none without a selection.
    pub fn selected_styled(&self) -> Option<StyledText> {
        let palette = self.shared.palette.lock_ignoring_poison().clone();
        self.shared.own.lock().selected_styled(&palette)
    }
}
