//! What every text view over a document shares: the serial that tells editors apart off the main thread, TextKit 2
//! ranges and rectangles of UTF-16 offsets, and edits made as one undoable step.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSTextContentStorage, NSTextElementProvider, NSTextInputClient, NSTextRange, NSTextStorage, NSTextView,
};
use objc2_foundation::{NSRange, NSRect};

use crate::util::{ns, undo_step};

/// The number that tells an editor apart from every other one while the app runs, which callbacks from other threads
/// carry instead of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EditorSerial(u64);

impl EditorSerial {
    /// The serial whose number is `number`, as a view's tag carries it.
    pub const fn new(number: u64) -> EditorSerial {
        EditorSerial(number)
    }

    /// The serial's number.
    pub const fn get(self) -> u64 {
        self.0
    }
}

static NEXT_SERIAL: AtomicU64 = AtomicU64::new(1);

/// A serial no editor had before.
pub fn new_serial() -> EditorSerial {
    EditorSerial(NEXT_SERIAL.fetch_add(1, Ordering::Relaxed))
}

/// The TextKit 2 range of the UTF-16 offsets `range`.
pub fn text_range(content: &NSTextContentStorage, range: &Range<usize>) -> Option<Retained<NSTextRange>> {
    let start = content.documentRange().location();
    let from = content.locationFromLocation_withOffset(&start, isize::try_from(range.start).ok()?)?;
    let to = content.locationFromLocation_withOffset(&start, isize::try_from(range.end).ok()?)?;
    NSTextRange::initWithLocation_endLocation(NSTextRange::alloc(), &from, Some(&to))
}

/// The rectangle of `range`'s first line in `view`'s coordinates; TextKit 2 answers this for input methods.
pub fn rect_of(view: &NSTextView, range: Range<usize>) -> Option<NSRect> {
    let window = view.window()?;
    // SAFETY: A range within the text; no actual range is asked for.
    let screen = unsafe {
        view.firstRectForCharacterRange_actualRange(
            NSRange::new(range.start, range.end - range.start),
            std::ptr::null_mut(),
        )
    };
    let in_window = window.convertRectFromScreen(screen);
    Some(view.convertRect_fromView(in_window, None))
}

/// Replaces `edits`, UTF-16 ranges from the last to the first, in `view` and its `storage` as one undoable step that
/// flows into the document model like typing; whether the view took every one.
pub fn apply_edits(view: &NSTextView, storage: &NSTextStorage, edits: Vec<(Range<usize>, String)>) -> bool {
    let mut took = true;
    undo_step(view, || {
        for (range, text) in edits {
            let range = NSRange::new(range.start, range.end - range.start);
            let text = ns(&text);
            if view.shouldChangeTextInRange_replacementString(range, Some(&text)) {
                storage.replaceCharactersInRange_withString(range, &text);
                view.didChangeText();
            } else {
                took = false;
            }
        }
    });
    took
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serials_are_never_handed_out_twice() {
        assert_ne!(new_serial(), new_serial());
        let serial = new_serial();
        assert_eq!(EditorSerial::new(serial.get()), serial);
    }
}
