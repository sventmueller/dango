//! A row of a workspace list, whose selection stays grey whether or not the list has the keyboard focus.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSColor, NSTableRowView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

define_class!(
    // SAFETY: NSTableRowView has no subclassing requirements and `QuietRow` does not implement Drop.
    /// A row of a workspace list that is never emphasized, so its selection draws grey.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWorkspaceRowView"]
    pub(crate) struct QuietRow;

    unsafe impl NSObjectProtocol for QuietRow {}

    impl QuietRow {
        /// The table emphasizes its rows while it is the first responder.
        #[unsafe(method(setEmphasized:))]
        fn set_emphasized(&self, _emphasized: bool) {
            // SAFETY: The superclass's own setter, with its signature.
            let _: () = unsafe { msg_send![super(self), setEmphasized: false] };
        }
    }
);

impl QuietRow {
    /// A new row view.
    pub(crate) fn make(mtm: MainThreadMarker) -> Retained<NSTableRowView> {
        // SAFETY: NSObject's designated initializer, called once on the newly allocated view.
        let this: Retained<QuietRow> = unsafe { msg_send![Self::alloc(mtm), init] };
        Retained::into_super(this)
    }
}

/// How far a [`WideRow`]'s selection keeps from the list's leading and trailing edge and from the next row.
const WIDE_INSET: (f64, f64, f64) = (0.0, 8.0, 1.0);
/// How much of the system's selection colour a [`WideRow`] draws.
const SELECTION_ALPHA: f64 = 0.5;
/// The rounding of a [`WideRow`]'s selection.
const WIDE_RADIUS: f64 = 6.0;

define_class!(
    // SAFETY: NSTableRowView has no subclassing requirements and `WideRow` does not implement Drop.
    /// A row of a workspace list whose grey selection reaches nearly to the list's edges, past a name set in to the
    /// panel's title.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWorkspaceWideRowView"]
    pub(crate) struct WideRow;

    unsafe impl NSObjectProtocol for WideRow {}

    impl WideRow {
        /// The table emphasizes its rows while it is the first responder.
        #[unsafe(method(setEmphasized:))]
        fn set_emphasized(&self, _emphasized: bool) {
            // SAFETY: The superclass's own setter, with its signature.
            let _: () = unsafe { msg_send![super(self), setEmphasized: false] };
        }

        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            let rect = NSRect::new(
                NSPoint::new(bounds.origin.x + WIDE_INSET.0, bounds.origin.y + WIDE_INSET.2),
                NSSize::new(
                    bounds.size.width - WIDE_INSET.0 - WIDE_INSET.1,
                    bounds.size.height - 2.0 * WIDE_INSET.2,
                ),
            );
            // Half the system's colour: the source lists beside it draw their selection over vibrancy, which lightens it.
            NSColor::unemphasizedSelectedContentBackgroundColor()
                .colorWithAlphaComponent(SELECTION_ALPHA)
                .setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, WIDE_RADIUS, WIDE_RADIUS).fill();
        }
    }
);

impl WideRow {
    /// A new row view.
    pub(crate) fn make(mtm: MainThreadMarker) -> Retained<NSTableRowView> {
        // SAFETY: NSObject's designated initializer, called once on the newly allocated view.
        let this: Retained<WideRow> = unsafe { msg_send![Self::alloc(mtm), init] };
        Retained::into_super(this)
    }
}
