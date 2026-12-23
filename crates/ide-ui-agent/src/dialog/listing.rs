//! The rows of an overlay's list as data: what the search finds in each and how to build its view. A list of an
//! account's apps holds thousands of rows, and laying them all out at once blocks the app for minutes, so only the
//! first ones a search finds are built.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2_app_kit::NSView;

/// How many rows a list builds at first, and how many more each time the user asks.
pub(crate) const PAGE: usize = 50;
/// From how many rows on a list shows its search without ⌘F.
pub(crate) const SEARCHED_FROM: usize = 11;

/// A row of a list that is built once it shows.
pub(crate) struct Item {
    /// What the search looks through, in lower case.
    text: String,
    build: Box<dyn Fn() -> Retained<NSView>>,
}

impl Item {
    /// The row `build` makes, found by any of `texts`.
    pub(crate) fn new(texts: &[&str], build: impl Fn() -> Retained<NSView> + 'static) -> Item {
        Item {
            text: texts.join("\n").to_lowercase(),
            build: Box::new(build),
        }
    }
}

/// The rows of a list with how many of them show at most.
pub(crate) struct Listing {
    items: RefCell<Vec<Item>>,
    limit: Cell<usize>,
}

impl Default for Listing {
    fn default() -> Listing {
        Listing {
            items: RefCell::new(Vec::new()),
            limit: Cell::new(PAGE),
        }
    }
}

impl Listing {
    pub(crate) fn set(&self, items: Vec<Item>) {
        *self.items.borrow_mut() = items;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.borrow().is_empty()
    }

    /// Whether the list is long enough to show its search without ⌘F.
    pub(crate) fn is_long(&self) -> bool {
        self.items.borrow().len() >= SEARCHED_FROM
    }

    pub(crate) fn show_more(&self) {
        self.limit.set(self.limit.get() + PAGE);
    }

    /// Shows the first page again, for another search.
    pub(crate) fn rewind(&self) {
        self.limit.set(PAGE);
    }

    /// The views of the rows that hold `query`, up to the limit, and how many more there are.
    pub(crate) fn views(&self, query: &str) -> (Vec<Retained<NSView>>, usize) {
        let items = self.items.borrow();
        let (shown, more) = page(items.iter().map(|item| item.text.as_str()), query, self.limit.get());
        (shown.into_iter().map(|at| (items[at].build)()).collect(), more)
    }
}

/// Which of the rows a search shows, of which each comes with whether it is a heading and whether the search finds it:
/// a heading shows with the found rows below it, also when the search finds its own words.
pub(crate) fn shown(rows: &[(bool, bool)]) -> Vec<bool> {
    let below = |at: usize| rows[at + 1..].iter().take_while(|(heading, _)| !heading);
    let shows = |(at, &(heading, found)): (usize, &(bool, bool))| {
        if heading {
            below(at).any(|(_, found)| *found)
        } else {
            found
        }
    };
    rows.iter().enumerate().map(shows).collect()
}

/// The places of the first `limit` of `texts` that hold `query`, and how many more hold it.
fn page<'a>(texts: impl Iterator<Item = &'a str>, query: &str, limit: usize) -> (Vec<usize>, usize) {
    let query = query.trim().to_lowercase();
    let mut found: Vec<usize> = texts
        .enumerate()
        .filter(|(_, text)| text.contains(&query))
        .map(|(at, _)| at)
        .collect();
    let more = found.len().saturating_sub(limit);
    found.truncate(limit);
    (found, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_shows_with_the_found_rows_below_it() {
        let (heading, row) = (true, false);
        let rows = [
            (heading, false),
            (row, true),
            (row, false),
            (heading, true),
            (row, false),
        ];
        assert_eq!(shown(&rows), [true, true, false, false, false]);
        assert_eq!(shown(&[(heading, true)]), [false]);
    }

    #[test]
    fn a_long_list_builds_a_page_and_counts_the_rest() {
        let texts: Vec<String> = (0..5000).map(|n| format!("app {n}")).collect();
        let (shown, more) = page(texts.iter().map(String::as_str), "", PAGE);
        assert_eq!((shown.len(), more), (PAGE, 5000 - PAGE));
        let (shown, more) = page(texts.iter().map(String::as_str), "", 2 * PAGE);
        assert_eq!((shown.len(), more), (2 * PAGE, 5000 - 2 * PAGE));
    }

    #[test]
    fn a_search_finds_rows_beyond_the_first_page_in_any_case() {
        let texts: Vec<String> = (0..500).map(|n| format!("app {n}")).collect();
        let (shown, more) = page(texts.iter().map(String::as_str), " APP 499 ", PAGE);
        assert_eq!((shown, more), (vec![499], 0));
        let (none, more) = page(texts.iter().map(String::as_str), "nothing", PAGE);
        assert_eq!((none.len(), more), (0, 0));
    }
}
