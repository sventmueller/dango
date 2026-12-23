//! The scrollbar of a terminal view and what it keeps: it draws the marks over its slot; `scrollbar` moves it.

use std::cell::{Cell, OnceCell, RefCell};
use std::time::Instant;

use ide_terminal::session::ScrollMark;
use ide_ui_common::util::guarded;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSScroller, NSScrollerPart, NSScrollerStyle};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

/// A mark's height in points.
pub(crate) const MARK_HEIGHT: f64 = 2.0;

/// What the scrollbar keeps.
pub(crate) struct Bar {
    /// Each mark's place from the slot's top, 0 to 1, in drawing order.
    pub(crate) marks: RefCell<Vec<(f64, ScrollMark)>>,
    /// The marks are to be read again.
    pub(crate) stale: Cell<bool>,
    pub(crate) read: Cell<Option<Instant>>,
    /// The view's distance from the live screen in lines when the scrollbar last looked.
    pub(crate) offset: Cell<Option<usize>>,
    pub(crate) linger_until: Cell<Option<Instant>>,
    /// A look after `linger_until` is due.
    pub(crate) pending: Cell<bool>,
}

define_class!(
    // SAFETY: NSScroller has no subclassing requirements and `ScrollBar` does not implement Drop.
    /// The terminal view's scrollbar, which draws the marks over the slot and sends the view that owns it `termScrolled:`.
    #[unsafe(super(NSScroller))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermTerminalScroller"]
    #[ivars = Bar]
    pub(crate) struct ScrollBar;

    unsafe impl NSObjectProtocol for ScrollBar {}

    impl ScrollBar {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), drawRect: dirty] };
            guarded((), || self.draw_marks());
        }
    }
);

fn colour_of(mark: ScrollMark) -> Retained<NSColor> {
    match mark {
        ScrollMark::Prompt => NSColor::secondaryLabelColor(),
        ScrollMark::Hit => NSColor::systemYellowColor(),
        ScrollMark::Failed => NSColor::systemRedColor(),
    }
}

/// The scrollbar of a terminal view, built the first time the view has history.
#[derive(Default)]
pub(crate) struct Scroller {
    pub(crate) bar: OnceCell<Retained<ScrollBar>>,
}

impl ScrollBar {
    pub(crate) fn new(mtm: MainThreadMarker, view: &AnyObject, frame: NSRect) -> Retained<ScrollBar> {
        let this = Self::alloc(mtm).set_ivars(Bar {
            marks: RefCell::new(vec![]),
            stale: Cell::new(true),
            read: Cell::new(None),
            offset: Cell::new(None),
            linger_until: Cell::new(None),
            pending: Cell::new(false),
        });
        // SAFETY: NSScroller's designated initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setScrollerStyle(NSScrollerStyle::Overlay);
        this.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        this.setEnabled(true);
        this.setHidden(true);
        // SAFETY: A control holds its target weakly; the terminal view has the action and owns the scroller.
        unsafe {
            this.setTarget(Some(view));
            this.setAction(Some(sel!(termScrolled:)));
        }
        this
    }

    fn draw_marks(&self) {
        let marks = self.ivars().marks.borrow();
        if marks.is_empty() {
            return;
        }
        let slot = self.rectForPart(NSScrollerPart::KnobSlot);
        let slot = if slot.size.height > 0.0 { slot } else { self.bounds() };
        let flipped = self.isFlipped();
        let inset = (slot.size.width * 0.2).round();
        let mut colour = None;
        for &(fraction, mark) in marks.iter() {
            if colour != Some(mark) {
                colour = Some(mark);
                colour_of(mark).setFill();
            }
            let along = fraction * (slot.size.height - MARK_HEIGHT);
            let y = if flipped {
                slot.origin.y + along
            } else {
                slot.origin.y + slot.size.height - MARK_HEIGHT - along
            };
            NSBezierPath::fillRect(NSRect::new(
                NSPoint::new(slot.origin.x + inset, y.round()),
                NSSize::new((slot.size.width - 2.0 * inset).max(1.0), MARK_HEIGHT),
            ));
        }
    }
}
