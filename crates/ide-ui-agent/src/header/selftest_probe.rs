//! What the self-test reads from and does with the parts of `header.rs`, kept out of its production code.

use super::*;

impl Header {
    /// The Remote Control button's tooltip, while it shows.
    pub(crate) fn remote_tip(&self) -> Option<String> {
        let tip = self.remote.toolTip().map(|t| t.to_string());
        tip.filter(|_| !self.remote.isHidden())
    }

    /// The badge over the conversation, while it shows.
    pub(crate) fn badge(&self) -> Option<String> {
        (!self.badge.isHidden()).then(|| self.badge.stringValue().to_string())
    }

    /// The height of each button's symbol, hidden buttons' too.
    pub(crate) fn symbol_heights(&self) -> Vec<f64> {
        [
            &self.remote,
            &self.subagents,
            &self.background,
            &self.focus,
            &self.bookmark,
            &self.hand_over,
            &self.history,
            &self.new,
        ]
        .map(|button| button.intrinsicContentSize().height)
        .to_vec()
    }

    /// The size of the title's text and the head's height.
    pub(crate) fn size_seen(&self) -> (f64, f64) {
        let font = self.title.font().map_or(0.0, |font| font.pointSize());
        (font, self.height.constant())
    }

    /// The width the title takes, the width its whole text would need, and the head's width, for the self-test.
    pub(crate) fn title_widths(&self) -> (f64, f64, f64) {
        self.view.layoutSubtreeIfNeeded();
        (
            self.title.frame().size.width,
            self.title.intrinsicContentSize().width,
            self.view.frame().size.width,
        )
    }
}
