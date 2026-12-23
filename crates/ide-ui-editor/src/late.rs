//! Edits that reach a part of the editor while code further up the stack has it in use, as AppKit calling back can
//! cause: they wait here, because a part that missed one would lie beside its text until it is set anew.

use std::cell::RefCell;

use ide_document::Change;

/// The changes one part of an editor has yet to follow, in the order they were made.
#[derive(Default)]
pub(crate) struct Late(RefCell<Vec<Change>>);

impl Late {
    /// Moves `part` along with the changes that waited and with `change` after them. While `part` is in use `change`
    /// waits too, and the answer is false: the caller comes back without one once the part is free.
    pub(crate) fn follow<T>(
        &self,
        part: &RefCell<T>,
        change: Option<&Change>,
        mut step: impl FnMut(&mut T, &Change),
    ) -> bool {
        let Ok(mut part) = part.try_borrow_mut() else {
            self.0.borrow_mut().extend(change.cloned());
            return false;
        };
        for waited in self.0.take() {
            step(&mut part, &waited);
        }
        if let Some(change) = change {
            step(&mut part, change);
        }
        true
    }

    #[cfg(any(feature = "lsp", test))]
    pub(crate) fn waits(&self) -> bool {
        !self.0.borrow().is_empty()
    }

    /// Drops what waits, for a part that is set anew for the text as it is now.
    pub(crate) fn clear(&self) {
        self.0.take();
    }
}

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::*;

    fn insertion(document: &mut Document, at: usize, text: &str) -> Change {
        document
            .apply(Edit {
                range_utf16: at..at,
                text: text.to_string(),
            })
            .unwrap()
    }

    #[test]
    fn a_change_made_while_the_part_is_in_use_is_followed_before_the_next_one() {
        let mut document = Document::untitled("abc");
        let (first, second) = (insertion(&mut document, 0, "x"), insertion(&mut document, 1, "yy"));
        let (late, part) = (Late::default(), RefCell::new(Vec::new()));
        let step = |seen: &mut Vec<usize>, change: &Change| seen.push(change.text_utf16);

        let in_use = part.borrow();
        assert!(!late.follow(&part, Some(&first), step));
        assert!(late.waits());
        drop(in_use);

        assert!(late.follow(&part, Some(&second), step));
        assert_eq!(*part.borrow(), [1, 2]);
        assert!(!late.waits());
        assert!(late.follow(&part, None, step));
        assert_eq!(part.borrow().len(), 2, "nothing is followed twice");
    }

    #[test]
    fn a_part_set_anew_follows_none_of_the_changes_before() {
        let mut document = Document::untitled("abc");
        let change = insertion(&mut document, 0, "x");
        let (late, part) = (Late::default(), RefCell::new(0));
        let in_use = part.borrow();
        assert!(!late.follow(&part, Some(&change), |count, _| *count += 1));
        drop(in_use);
        late.clear();
        assert!(late.follow(&part, None, |count, _| *count += 1));
        assert_eq!(*part.borrow(), 0);
    }
}
