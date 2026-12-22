//! The self-test's hooks of `suggest.rs`.

use super::*;

/// The labels `suggestions` shows.
pub fn labels(suggestions: &Suggestions) -> Vec<String> {
    suggestions.items.borrow().iter().map(|i| i.label.clone()).collect()
}
