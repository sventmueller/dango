//! The view that counts from its top.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Flipped` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFlippedView"]
    struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// A view whose origin is at its top, as the document of a scroll view that starts at the top.
pub fn flipped(mtm: MainThreadMarker) -> Retained<NSView> {
    // SAFETY: NSView's initializer, called once on the newly allocated object.
    let view: Retained<Flipped> = unsafe { msg_send![Flipped::alloc(mtm), init] };
    Retained::into_super(view)
}
