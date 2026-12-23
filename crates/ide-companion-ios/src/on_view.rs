//! When a fetched text is really before the user: its screen is in front and the text is set, neither still loading nor
//! failed nor left out for a reason. The acceptance of an order at high risk waits for that (`order.rs`).

#[derive(Debug, Default)]
pub(crate) struct OnView {
    in_front: bool,
    set: bool,
    told: bool,
}

impl OnView {
    /// The screen came to the front or left it; whether the text is on view now for the first time.
    pub(crate) fn front(&mut self, in_front: bool) -> bool {
        self.in_front = in_front;
        self.first()
    }

    /// The text was set, or taken away for a waiting state, an error or a reason; whether it is on view now for the first
    /// time.
    pub(crate) fn text(&mut self, set: bool) -> bool {
        self.set = set;
        self.first()
    }

    fn first(&mut self) -> bool {
        let now = self.in_front && self.set && !self.told;
        self.told |= now;
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_counts_once_it_is_set_on_the_screen_in_front() {
        let mut slow = OnView::default();
        assert!(!slow.front(true), "it still loads");
        assert!(slow.text(true));
        let mut quick = OnView::default();
        assert!(!quick.text(true), "the screen still slides in");
        assert!(quick.front(true));
    }

    #[test]
    fn a_text_that_failed_or_came_after_the_user_left_does_not_count() {
        let mut view = OnView::default();
        assert!(!view.front(true) && !view.text(false), "it failed");
        assert!(
            !view.front(false) && !view.text(true),
            "the user went back before it came"
        );
        assert!(view.front(true), "back on the screen it is there");
    }

    #[test]
    fn it_is_told_once() {
        let mut view = OnView::default();
        view.front(true);
        assert!(view.text(true));
        assert!(!view.text(false) && !view.text(true) && !view.front(true));
    }
}
