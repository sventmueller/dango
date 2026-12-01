//! The self-test's hooks of `mouse.rs`.

use super::*;

impl MouseState {
    /// Whether the pointing hand shows, for the self-test.
    pub(crate) fn hand(&self) -> bool {
        self.hand.get()
    }
}

impl TerminalView {
    /// Selects what a double click at screen cell `point` selects and returns its text, for the self-test.
    pub fn double_click_at(&self, point: Point) -> Option<String> {
        self.with_session(term_session::Session::clear_selection);
        if !select_smart(self, point) {
            self.with_session(|session| session.select(SelectionKind::Word, point, CellSide::Left));
        }
        self.ivars().screen.refresh(self, true);
        self.ivars().process.selected_text()
    }

    /// Selects the rectangle between screen cells `from` and `to` as ⌥-drag does and returns its text.
    pub fn block_select(&self, from: Point, to: Point) -> Option<String> {
        self.with_session(|session| {
            session.select(SelectionKind::Block, from, CellSide::Left);
            session.extend_selection(to, CellSide::Right);
        });
        self.ivars().screen.refresh(self, true);
        self.ivars().process.selected_text()
    }
}
