//! The text layout fragments on screen as an editor read them last, and what makes them stale.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::NSTextLayoutFragment;
use objc2_foundation::NSRect;

/// Where a paragraph on screen lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// Its first logical line, from 0.
    pub(crate) line: usize,
    /// Its frame in the view's coordinates.
    pub(crate) rect: NSRect,
    /// Whether it is the text's last paragraph.
    pub(crate) ends_text: bool,
}

impl Place {
    pub(crate) fn bottom(&self) -> f64 {
        self.rect.origin.y + self.rect.size.height
    }
}

/// What the layout looked like when the fragments were read; another key means they may lie elsewhere now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Key {
    pub(crate) revision: ide_document::Revision,
    pub(crate) generation: u64,
    pub(crate) width: u64,
    pub(crate) container: u64,
    pub(crate) font: u64,
}

/// The fragments of one layout pass, top to bottom.
pub(crate) struct Seen {
    pub(crate) key: Option<Key>,
    /// The heights of the view in which every fragment is in `places`, open at the text's ends.
    pub(crate) covered: Range<f64>,
    pub(crate) places: Vec<Place>,
    pub(crate) fragments: Vec<Retained<NSTextLayoutFragment>>,
}

impl Seen {
    /// The fragments that reach into the heights `top..=bottom` of the view, top to bottom.
    pub(crate) fn within(&self, top: f64, bottom: f64) -> impl Iterator<Item = (&Place, &NSTextLayoutFragment)> {
        let range = within(&self.places, top, bottom);
        self.places[range.clone()]
            .iter()
            .zip(self.fragments[range].iter().map(|f| &**f))
    }
}

/// The indices of the places of `places` that reach into the heights `top..=bottom`.
pub(crate) fn within(places: &[Place], top: f64, bottom: f64) -> Range<usize> {
    let first = places.partition_point(|p| p.bottom() <= top);
    let last = first + places[first..].partition_point(|p| p.rect.origin.y <= bottom);
    first..last
}

/// The fragments read last and what makes them stale, in the view's ivars.
#[derive(Default)]
pub(crate) struct Cache {
    pub(crate) seen: RefCell<Option<Rc<Seen>>>,
    /// Raised by whatever lays the text out again without an edit.
    pub(crate) generation: Cell<u64>,
}

impl Cache {
    /// About the bytes of the view's own record of the fragments read last, leaving out TextKit's layout it keeps.
    pub(crate) fn held(&self) -> usize {
        self.seen.borrow().as_ref().map_or(0, |seen| {
            seen.places.capacity() * size_of::<Place>()
                + seen.fragments.capacity() * size_of::<Retained<NSTextLayoutFragment>>()
        })
    }

    /// Lets go of the fragments read last, which the next layout pass reads again, as under memory pressure (E315).
    pub(crate) fn forget(&self) {
        self.seen.take();
        self.generation.set(self.generation.get() + 1);
    }
}
