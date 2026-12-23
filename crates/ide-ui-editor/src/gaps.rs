//! The text system's side of the gaps that insets open in a line (E81): a layout manager that keeps the caret and the
//! selection off them, and the line fragments that everything drawn beside the text reads.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSObjectProtocol, NSRect};

pub(crate) struct GapIvars {
    /// The offset after each gap's character, the gap's width and whether the caret stands at its left edge, ordered
    /// by offset.
    pub(crate) gaps: std::cell::RefCell<Rc<[(usize, f64, bool)]>>,
}

define_class!(
    // SAFETY: NSTextLayoutManager may be subclassed; `GapLayoutManager` overrides one method, calls the superclass's
    // implementation from it, and does not implement Drop.
    #[unsafe(super(objc2_app_kit::NSTextLayoutManager))]
    #[name = "IDEGapLayoutManager"]
    #[ivars = GapIvars]
    pub(crate) struct GapLayoutManager;

    unsafe impl NSObjectProtocol for GapLayoutManager {}

    impl GapLayoutManager {
        #[unsafe(method(enumerateTextSegmentsInRange:type:options:usingBlock:))]
        fn enumerate_segments(
            &self,
            range: &objc2_app_kit::NSTextRange,
            kind: objc2_app_kit::NSTextLayoutManagerSegmentType,
            options: objc2_app_kit::NSTextLayoutManagerSegmentOptions,
            block: &block2::DynBlock<SegmentFn<'_>>,
        ) {
            let moved = crate::util::guarded(None, || self.moved_segments(block));
            let block = moved.as_deref().unwrap_or(block);
            // SAFETY: The superclass's implementation of this method, passed the caller's arguments and a block of the
            // caller's block type.
            let _: () = unsafe {
                msg_send![super(self), enumerateTextSegmentsInRange: range, type: kind, options: options, usingBlock: block]
            };
        }
    }
);

/// TextKit 2 puts the caret after a kerned character in the middle of the kern: a segment that starts there starts at
/// the gap's right edge instead, and one that ends there ends at its left edge. A caret before ghost text stands at the
/// gap's left edge, so the proposal follows it.
pub(crate) fn caret_right_of_gap(gaps: &[(usize, f64, bool)], mut rect: NSRect, from: isize, to: isize) -> NSRect {
    let gap_at = |offset: isize| {
        let offset = usize::try_from(offset).ok()?;
        let index = gaps.partition_point(|(end, _, _)| *end < offset);
        gaps.get(index)
            .filter(|(end, _, _)| *end == offset)
            .map(|(_, w, left)| (*w / 2.0, *left))
    };
    match gap_at(from) {
        Some((half, true)) if to == from => rect.origin.x -= half,
        Some((half, _)) => {
            rect.origin.x += half;
            rect.size.width = (rect.size.width - half).max(0.0);
        }
        None => {}
    }
    if to > from
        && let Some((half, _)) = gap_at(to)
    {
        rect.size.width = (rect.size.width - half).max(0.0);
    }
    rect
}

/// The block TextKit hands each text segment to: the segment's range, its rect, baseline and text container.
type SegmentFn<'a> = dyn Fn(
        *mut objc2_app_kit::NSTextRange,
        NSRect,
        f64,
        std::ptr::NonNull<objc2_app_kit::NSTextContainer>,
    ) -> objc2::runtime::Bool
    + 'a;

impl GapLayoutManager {
    /// `block` behind a block that moves each segment off the gaps' kerns, or `None` while there are no gaps to move it
    /// off; the gaps are only read on the main thread, which is the one that writes them.
    fn moved_segments<'a>(&self, block: &'a block2::DynBlock<SegmentFn<'a>>) -> Option<block2::RcBlock<SegmentFn<'a>>> {
        objc2::MainThreadMarker::new()?;
        let gaps = self.ivars().gaps.try_borrow().ok()?.clone();
        if gaps.is_empty() {
            return None;
        }
        let content = self.textContentManager()?;
        let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
        Some(block2::RcBlock::new(
            move |segment: *mut objc2_app_kit::NSTextRange,
                  rect: NSRect,
                  baseline: f64,
                  container: std::ptr::NonNull<objc2_app_kit::NSTextContainer>| {
                crate::util::guarded(objc2::runtime::Bool::NO, || {
                    // SAFETY: TextKit passes a valid text range or none, alive for the call.
                    let segment = unsafe { segment.as_ref() };
                    let rect = match segment {
                        Some(segment) => {
                            let offset =
                                |location: &objc2::runtime::ProtocolObject<dyn objc2_app_kit::NSTextLocation>| {
                                    objc2_app_kit::NSTextElementProvider::offsetFromLocation_toLocation(
                                        &*content, &start, location,
                                    )
                                };
                            let (from, to) = (offset(&segment.location()), offset(&segment.endLocation()));
                            caret_right_of_gap(&gaps, rect, from, to)
                        }
                        None => rect,
                    };
                    let segment = segment.map_or(std::ptr::null_mut(), |s| std::ptr::from_ref(s).cast_mut());
                    block.call((segment, rect, baseline, container))
                })
            },
        ))
    }

    /// A layout manager that knows no gaps yet.
    pub(crate) fn new() -> Retained<GapLayoutManager> {
        let this = Self::alloc().set_ivars(GapIvars {
            gaps: std::cell::RefCell::new(Rc::new([])),
        });
        // SAFETY: NSTextLayoutManager's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// The line fragments of `fragment`; none before TextKit laid it out, when it answers nil although its header says it
/// never does.
pub(crate) fn line_fragments(
    fragment: &objc2_app_kit::NSTextLayoutFragment,
) -> Option<objc2::rc::Retained<objc2_foundation::NSArray<objc2_app_kit::NSTextLineFragment>>> {
    // SAFETY: `textLineFragments` takes no arguments and returns an array of line fragments, or nil before layout.
    unsafe { objc2::msg_send![fragment, textLineFragments] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_stands_right_of_an_inlay_gap_and_left_of_ghost_text() {
        let rect = |x: f64, width: f64| {
            NSRect::new(
                objc2_foundation::NSPoint::new(x, 0.0),
                objc2_foundation::NSSize::new(width, 10.0),
            )
        };
        let hint = [(5, 20.0, false)];
        assert_eq!(caret_right_of_gap(&hint, rect(50.0, 0.0), 5, 5).origin.x, 60.0);
        let ghost = [(5, 20.0, true)];
        assert_eq!(caret_right_of_gap(&ghost, rect(50.0, 0.0), 5, 5).origin.x, 40.0);
        let selected = caret_right_of_gap(&ghost, rect(50.0, 30.0), 5, 8);
        assert_eq!(
            (selected.origin.x, selected.size.width),
            (60.0, 20.0),
            "a selection after it starts past the gap"
        );
    }
}
