//! The timeline at another text size: every card is built anew and measured again.

use super::Timeline;

impl Timeline {
    /// Builds the cards anew at the text size the user chose; a hidden timeline does so once it shows again.
    pub(crate) fn text_size_changed(&self) {
        self.rebuild_pinned(None);
        self.heights.borrow_mut().forget_published();
        self.stock.forget_all();
        let following = self.follows();
        if !self.screen.is_visible() {
            self.backlog.hold(following);
            self.backlog.lose_rows();
            return;
        }
        self.heights.borrow_mut().forget_corrections();
        self.table.reloadData();
        if following {
            self.scroll_to_end();
        }
    }
}
