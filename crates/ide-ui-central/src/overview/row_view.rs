//! The ground of the overview's rows: the entries of a group stand in one rounded box, with a line between each two that
//! starts at their text, as in macOS's own grouped lists.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBezierPath, NSGraphicsContext, NSTableRowView, NSUserInterfaceLayoutDirection, NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

use ide_ui_common::paint;
use ide_ui_common::util::guarded;

use super::cells::{PADDING, column, text_start};

const RADIUS: f64 = 8.0;

/// Which ends of its group's box a row is.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Ends {
    pub(super) first: bool,
    pub(super) last: bool,
}

define_class!(
    // SAFETY: NSTableRowView has no subclassing requirements and `EntryRow` does not implement Drop.
    /// The row of an entry; a heading's row draws nothing of its own.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralEntryRow"]
    #[ivars = Option<Ends>]
    pub(super) struct EntryRow;

    unsafe impl NSObjectProtocol for EntryRow {}

    impl EntryRow {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// The table emphasizes its rows while it is the first responder; the texts keep their colours.
        #[unsafe(method(setEmphasized:))]
        fn set_emphasized(&self, _emphasized: bool) {
            // SAFETY: The superclass's own setter, with its signature.
            let _: () = unsafe { msg_send![super(self), setEmphasized: false] };
        }

        #[unsafe(method(drawBackgroundInRect:))]
        fn draw_background(&self, _dirty: NSRect) {
            guarded((), || {
                if let Some(ends) = *self.ivars() {
                    self.draw(ends);
                }
            });
        }

        /// Drawn with the box, whose corners it takes.
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _dirty: NSRect) {}
    }
);

impl EntryRow {
    /// The row of an entry at `ends` of its box, or of a heading.
    pub(super) fn make(mtm: MainThreadMarker, ends: Option<Ends>) -> Retained<NSTableRowView> {
        let this = Self::alloc(mtm).set_ivars(ends);
        // SAFETY: NSTableRowView's initializer, called once on the newly allocated object.
        let this: Retained<EntryRow> = unsafe { msg_send![super(this), init] };
        this.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::DuringViewResize);
        Retained::into_super(this)
    }

    fn draw(&self, ends: Ends) {
        let size = self.bounds().size;
        let (x, width) = column(size.width);
        // An end that goes on into the next row has its round corners outside of this one.
        let above = if ends.first { 0.0 } else { RADIUS };
        let below = if ends.last { 0.0 } else { RADIUS };
        let part = NSRect::new(NSPoint::new(x, -above), NSSize::new(width, size.height + above + below));
        NSGraphicsContext::saveGraphicsState_class();
        NSBezierPath::clipRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(part, RADIUS, RADIUS);
        paint::fill().setFill();
        path.fill();
        if self.isSelected() {
            paint::selected_inactive().setFill();
            path.fill();
        }
        if !ends.first {
            let from = text_start();
            let is_rtl = self.userInterfaceLayoutDirection() == NSUserInterfaceLayoutDirection::RightToLeft;
            let start = if is_rtl { x + PADDING } else { x + from };
            paint::border_faint().setFill();
            NSBezierPath::fillRect(NSRect::new(
                NSPoint::new(start, 0.0),
                NSSize::new(width - from - PADDING, 1.0),
            ));
        }
        NSGraphicsContext::restoreGraphicsState_class();
    }
}
