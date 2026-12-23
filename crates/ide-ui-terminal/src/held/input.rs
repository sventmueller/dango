//! The keyboard of a terminal view: what an input method composes and the key being interpreted.

pub(crate) mod latency;
pub(crate) mod model;

use std::cell::{Cell, Ref, RefCell};

use objc2::rc::Retained;
use objc2_app_kit::NSEvent;
use objc2_foundation::{NSRange, NSUInteger};

use self::model::Composition;

/// AppKit's `NSNotFound`, which ranges use to say "none".
pub(crate) const NOT_FOUND: NSUInteger = NSUInteger::MAX >> 1;

/// The keyboard of a terminal view: what an input method composes and the key being interpreted.
#[derive(Default)]
pub(crate) struct KeyState {
    pub(crate) composition: Composition,
    /// The key being interpreted while `interpretKeyEvents:` runs.
    pub(crate) event: RefCell<Option<Retained<NSEvent>>>,
    /// An input method or the text system answered the key being interpreted.
    pub(crate) answered: Cell<bool>,
}

/// The location and length `part` as AppKit's range, which says "none" with a location of its own.
pub(crate) fn range(part: Option<(usize, usize)>) -> NSRange {
    let (location, length) = part.unwrap_or((NOT_FOUND, 0));
    NSRange::new(location, length)
}

impl KeyState {
    pub(crate) fn has_marked(&self) -> bool {
        self.composition.is_on()
    }

    pub(crate) fn marked(&self) -> Ref<'_, String> {
        self.composition.text()
    }

    pub(crate) fn marked_selection(&self) -> NSRange {
        range(self.composition.selection())
    }

    pub(crate) fn marked_range(&self) -> NSRange {
        range(self.composition.range())
    }
}
