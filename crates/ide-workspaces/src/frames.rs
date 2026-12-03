//! The windows of a window's tabs as a book: each tab's window once it is built, what builds it again while it is
//! not, as after a restore or a long time off screen, and the tab whose window had the keyboard last, which a window
//! that goes no longer is.

use std::collections::HashMap;

/// What the book knows a tab's window by.
pub trait OfTab {
    /// The tab the window shows.
    fn tab(&self) -> u64;
}

impl<T: OfTab> OfTab for std::rc::Rc<T> {
    fn tab(&self) -> u64 {
        (**self).tab()
    }
}

/// The windows of the tabs: `F` once built, `R` what builds one again while it is not.
pub struct Book<F, R> {
    built: Vec<F>,
    unbuilt: HashMap<u64, R>,
    /// The tab whose window had the keyboard last, whose sidebar the next tab of its group takes over.
    last_key: Option<u64>,
}

impl<F: OfTab + Clone, R> Default for Book<F, R> {
    fn default() -> Self {
        Book::new()
    }
}

impl<F: OfTab + Clone, R> Book<F, R> {
    /// A book without windows.
    pub fn new() -> Self {
        Book {
            built: Vec::new(),
            unbuilt: HashMap::new(),
            last_key: None,
        }
    }

    /// The window of tab `tab`, once built.
    pub fn of(&self, tab: u64) -> Option<F> {
        self.built.iter().find(|frame| frame.tab() == tab).cloned()
    }

    /// The windows built, in the order they were.
    pub fn built(&self) -> &[F] {
        &self.built
    }

    /// Whether no window is built.
    pub fn is_empty(&self) -> bool {
        self.built.is_empty()
    }

    /// Adds a window built now.
    pub fn add(&mut self, frame: F) {
        self.built.push(frame);
    }

    /// Keeps `recipe` to build tab `tab`'s window once it is needed.
    pub fn keep(&mut self, tab: u64, recipe: R) {
        self.unbuilt.insert(tab, recipe);
    }

    /// Takes what builds tab `tab`'s window, once.
    pub fn take(&mut self, tab: u64) -> Option<R> {
        self.unbuilt.remove(&tab)
    }

    /// Whether tab `tab`'s window waits to be built.
    pub fn waits(&self, tab: u64) -> bool {
        self.unbuilt.contains_key(&tab)
    }

    /// Forgets tab `tab`'s window, built or not; the one built, to be closed.
    pub fn forget(&mut self, tab: u64) -> Option<F> {
        self.unbuilt.remove(&tab);
        self.lost(tab);
        let at = self.built.iter().position(|frame| frame.tab() == tab)?;
        Some(self.built.remove(at))
    }

    /// Lets go of tab `tab`'s window, keeping `recipe` to build it again; the window, to be let go of.
    pub fn release(&mut self, tab: u64, recipe: R) -> Option<F> {
        let at = self.built.iter().position(|frame| frame.tab() == tab)?;
        self.unbuilt.insert(tab, recipe);
        self.lost(tab);
        Some(self.built.remove(at))
    }

    /// Takes every window built out, to be closed with the window.
    pub fn take_all(&mut self) -> Vec<F> {
        std::mem::take(&mut self.built)
    }

    /// The tab whose window had the keyboard last, while that window is built.
    pub fn last_key(&self) -> Option<u64> {
        self.last_key
    }

    /// Tab `tab`'s window took the keyboard; the tab whose window had it before, if another.
    pub fn took_key(&mut self, tab: u64) -> Option<u64> {
        self.last_key.replace(tab).filter(|before| *before != tab)
    }

    fn lost(&mut self, tab: u64) {
        if self.last_key == Some(tab) {
            self.last_key = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    struct Frame(u64);

    impl OfTab for Frame {
        fn tab(&self) -> u64 {
            self.0
        }
    }

    fn book() -> Book<Frame, &'static str> {
        let mut book = Book::new();
        for tab in [1, 2, 3] {
            book.add(Frame(tab));
        }
        book
    }

    #[test]
    fn a_forgotten_window_no_longer_has_the_keyboard_nor_builds_again() {
        let mut book = book();
        book.took_key(2);
        book.keep(2, "place");
        assert_eq!(book.forget(2), Some(Frame(2)));
        assert_eq!(book.last_key(), None);
        assert!(!book.waits(2));
        assert_eq!(book.of(2), None);
        assert_eq!(book.forget(2), None, "once");
        book.took_key(3);
        book.forget(1);
        assert_eq!(book.last_key(), Some(3), "another window keeps it");
    }

    #[test]
    fn a_released_window_waits_to_be_built_again_once() {
        let mut book = book();
        book.took_key(1);
        assert_eq!(book.release(1, "place"), Some(Frame(1)));
        assert_eq!(book.last_key(), None);
        assert_eq!(book.built(), [Frame(2), Frame(3)]);
        assert!(book.waits(1));
        assert_eq!(book.take(1), Some("place"));
        assert_eq!(book.take(1), None);
        assert_eq!(book.release(9, "place"), None, "a window not built is not released");
        assert!(!book.waits(9));
    }

    #[test]
    fn the_keyboard_moving_tells_where_it_was() {
        let mut book = book();
        assert_eq!(book.took_key(1), None);
        assert_eq!(book.took_key(1), None, "the same tab again");
        assert_eq!(book.took_key(3), Some(1));
        assert_eq!(book.take_all().len(), 3);
        assert!(book.is_empty());
    }
}
