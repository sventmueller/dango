//! A view over the text for what TextKit does not draw: the placeholders of folds and the carets and selections beyond
//! the first. It also knows where the insets are (E81), which the layout fragments draw, for their clicks, tooltips and
//! pointer. Clicks pass through to the text, except on an inset that does something.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSCursor, NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSStringDrawing, NSToolTipTag, NSView, NSViewToolTipOwner, NSWindowOrderingMode,
};
use objc2_foundation::{NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::util::{constant, guarded, ns};
use crate::view::EditorTextView;
use ide_ui_common::paint;

pub(crate) struct OverlayIvars {
    editor: Weak<EditorTextView>,
    /// The insets its tooltip areas and pointer are for: where each is, in the editor's coordinates, which the
    /// overlay shares, whether it has a tooltip and whether a click on it does something.
    offered: RefCell<Vec<(NSRect, bool, bool)>>,
    /// The top left of the part on screen when it last drew.
    drawn_at: Cell<Option<NSPoint>>,
    /// Whether it waits to draw again because it drew over lines a scroll just brought on screen.
    again: Cell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Overlay` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorOverlay"]
    #[ivars = OverlayIvars]
    pub(crate) struct Overlay;

    unsafe impl NSObjectProtocol for Overlay {}

    unsafe impl NSViewToolTipOwner for Overlay {
        #[unsafe(method_id(view:stringForToolTip:point:userData:))]
        unsafe fn tool_tip(
            &self,
            _view: &NSView,
            _tag: NSToolTipTag,
            point: NSPoint,
            _data: *mut std::ffi::c_void,
        ) -> Retained<NSString> {
            let text = guarded(None, || {
                let editor = self.ivars().editor.load()?;
                let point = self.convertPoint_toView(point, Some(&editor));
                editor.parts().extras().iter().find_map(|extra| extra.tooltip(&editor, point))
            });
            NSString::from_str(&text.unwrap_or_default())
        }
    }

    impl Overlay {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit = guarded(false, || {
                self.ivars()
                    .editor
                    .load()
                    .is_some_and(|editor| editor.parts().extras().iter().any(|extra| extra.hits(&editor, point)))
            });
            hit.then(|| self.retain().into_super())
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            guarded((), || {
                if let Some(editor) = self.ivars().editor.load() {
                    let point = editor.convertPoint_fromView(event.locationInWindow(), None);
                    for extra in editor.parts().extras().iter().filter(|extra| extra.hits(&editor, point)) {
                        extra.click(&editor, point);
                    }
                }
            });
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            guarded((), || self.point_at_insets());
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            guarded((), || self.draw(dirty));
        }

        #[unsafe(method(ideDrawAgain))]
        fn draw_again(&self) {
            self.ivars().again.set(false);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(idePointAgain))]
        fn point_again(&self) {
            guarded((), || {
                if let Some(window) = self.window() {
                    window.invalidateCursorRectsForView(self);
                }
            });
        }
    }
);

/// Puts an overlay over the part of `editor` on screen. It has a layer of its own: without one it would draw into the
/// text view's layer, under the layers TextKit 2 draws the text in. Covering only what is on screen keeps that layer
/// small in a long text. Its bounds have the editor's coordinates, so a scroll moves no tooltip area of it.
pub(crate) fn attach(editor: &EditorTextView) {
    let this = Overlay::alloc(editor.mtm()).set_ivars(OverlayIvars {
        editor: Weak::from(editor),
        offered: RefCell::new(Vec::new()),
        drawn_at: Cell::new(None),
        again: Cell::new(false),
    });
    // SAFETY: NSView's initializer, called once on the newly allocated object.
    let this: Retained<Overlay> = unsafe { msg_send![super(this), initWithFrame: editor.visibleRect()] };
    this.setBoundsOrigin(editor.visibleRect().origin);
    this.setWantsLayer(true);
    this.setAccessibilityElement(false);
    editor.addSubview_positioned_relativeTo(&this, NSWindowOrderingMode::Above, None);
    editor.ivars().around.overlay.put(&this);
}

/// How often TextKit told an editor it laid out the lines on screen, for the self-test.
#[cfg(feature = "selftest")]
pub static LAID_OUT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// TextKit laid out the lines on screen: the overlay moves over them and draws again, as what it draws follows the
/// layout.
pub(crate) fn laid_out(editor: &EditorTextView) {
    #[cfg(feature = "selftest")]
    LAID_OUT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(overlay) = editor.ivars().around.overlay.find::<Overlay>() {
        let subviews = editor.subviews();
        let on_top = subviews
            .lastObject()
            .is_some_and(|top| std::ptr::eq(&*top, &**overlay as &NSView));
        // TextKit may put views of its own over the overlay as it lays out, which would hide what the overlay draws.
        if !on_top {
            editor.addSubview_positioned_relativeTo(&overlay, NSWindowOrderingMode::Above, None);
        }
        // A layout after the overlay drew places the lines it drew over, and `follow` draws it from there.
        if overlay.ivars().again.replace(false) {
            overlay.cancel_draw_again();
        }
    }
    follow(editor);
}

/// Moves the overlay of `editor` and that of its diagnostics over the part on screen and draws it there.
pub fn follow(editor: &EditorTextView) {
    #[cfg(feature = "lsp")]
    crate::lsp::follow_squiggles(editor);
    if let Some(overlay) = editor.ivars().around.overlay.find::<Overlay>() {
        let seen = editor.visibleRect();
        if overlay.frame() != seen {
            overlay.setFrame(seen);
            overlay.setBoundsOrigin(seen.origin);
            overlay.point_again_soon();
        }
        overlay.setNeedsDisplay(true);
    }
}

/// Where a part shows something in `editor` that has a tooltip or takes a click, with which of both it is.
fn offers(editor: &EditorTextView) -> Vec<(NSRect, bool, bool)> {
    let extras = editor.parts().extras().iter();
    extras.flat_map(|extra| extra.offers(editor)).collect()
}

/// How long a scroll stops before the pointer areas follow it, in seconds.
const SETTLE: f64 = 0.15;

impl Overlay {
    fn draw(&self, dirty: NSRect) {
        let Some(editor) = self.ivars().editor.load() else {
            return;
        };
        let seen = editor.visibleRect().origin;
        if self.ivars().drawn_at.replace(Some(seen)) != Some(seen) {
            self.draw_again_soon();
        }
        crate::host::tools().draw_paused_line(&editor);
        self.draw_placeholders(&editor);
        let dirty = self.convertRect_toView(dirty, Some(&editor));
        for extra in editor.parts().extras() {
            extra.draw(&editor, dirty);
        }
        self.draw_carets(&editor);
        crate::vim::draw_block(&editor);
        self.offer_tooltips(&editor);
    }

    /// Draws again on the next turn of the run loop, unless TextKit lays the lines out before (`laid_out`). While the
    /// overlay draws over lines a scroll just brought on screen, TextKit 2 answers their places with the bottom of
    /// what shows; it knows them once the text is drawn.
    fn draw_again_soon(&self) {
        use objc2_foundation::NSObjectNSDelayedPerforming;
        self.ivars().again.set(true);
        let object: &objc2::runtime::NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the target until the call.
        unsafe {
            let modes = objc2_foundation::NSArray::from_slice(&[objc2_foundation::NSRunLoopCommonModes]);
            object.performSelector_withObject_afterDelay_inModes(objc2::sel!(ideDrawAgain), None, 0.0, &modes);
        }
    }

    /// Has the pointer areas set up again once a scroll has stopped for a moment, instead of at each of its frames;
    /// nothing while no inset on screen takes a click.
    fn point_again_soon(&self) {
        use objc2_foundation::NSObjectNSDelayedPerforming;
        if !self.ivars().offered.borrow().iter().any(|(_, _, action)| *action) {
            return;
        }
        let object: &objc2::runtime::NSObject = self;
        // SAFETY: Selectors without arguments that this class answers; the run loop retains the target until the call.
        unsafe {
            objc2::runtime::NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(
                object,
                objc2::sel!(idePointAgain),
                None,
            );
            let modes = objc2_foundation::NSArray::from_slice(&[objc2_foundation::NSRunLoopCommonModes]);
            object.performSelector_withObject_afterDelay_inModes(objc2::sel!(idePointAgain), None, SETTLE, &modes);
        }
    }

    fn cancel_draw_again(&self) {
        use objc2_foundation::NSObjectNSDelayedPerforming;
        let object: &objc2::runtime::NSObject = self;
        // SAFETY: Cancels the request `draw_again_soon` made with this target, selector and no argument.
        unsafe {
            objc2::runtime::NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(
                object,
                objc2::sel!(ideDrawAgain),
                None,
            );
        }
    }

    /// Gives every inset with a tooltip a tooltip area, which the overlay answers from the inset under the mouse; only
    /// when the insets or their places in the text changed since the last drawing, not when it merely scrolled.
    fn offer_tooltips(&self, editor: &EditorTextView) {
        let offers = offers(editor);
        if *self.ivars().offered.borrow() == offers {
            return;
        }
        self.removeAllToolTips();
        for (rect, _, _) in offers.iter().filter(|(_, tooltip, _)| *tooltip) {
            // SAFETY: The overlay owns its tooltip areas and answers them as their owner; no user data is passed.
            unsafe { self.addToolTipRect_owner_userData(*rect, self, std::ptr::null_mut()) };
        }
        *self.ivars().offered.borrow_mut() = offers;
        if let Some(window) = self.window() {
            window.invalidateCursorRectsForView(self);
        }
    }

    /// The pointing hand over every inset a click does something on.
    fn point_at_insets(&self) {
        let Some(editor) = self.ivars().editor.load() else {
            return;
        };
        for (rect, _, _) in offers(&editor).into_iter().filter(|(_, _, action)| *action) {
            self.addCursorRect_cursor(rect, &NSCursor::pointingHandCursor());
        }
    }

    /// A rounded box with an ellipsis after the first line of every fold on screen.
    fn draw_placeholders(&self, editor: &EditorTextView) {
        let size = editor.ivars().font_size.get() * 0.9;
        let attributes = NSDictionary::<NSString, objc2::runtime::AnyObject>::from_retained_objects(
            &[
                constant!(NSFontAttributeName),
                constant!(NSForegroundColorAttributeName),
            ],
            &[NSFont::systemFontOfSize(size).into(), paint::text_muted().into()],
        );
        for (rect, _) in super::fold::placeholders(editor) {
            paint::faint_ground().setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, 4.0, 4.0).fill();
            let dots = ns("…");
            // SAFETY: The attributes hold a font and a colour, as the method expects.
            let width = unsafe { dots.sizeWithAttributes(Some(&attributes)) }.width;
            let at = NSPoint::new(rect.origin.x + (rect.size.width - width) / 2.0, rect.origin.y - 1.0);
            // SAFETY: These attributes too hold only a font and a colour under AppKit's keys.
            unsafe { dots.drawAtPoint_withAttributes(at, Some(&attributes)) };
        }
    }

    /// The selections beyond the first as tinted areas, and their carets as lines.
    fn draw_carets(&self, editor: &EditorTextView) {
        let mut carets = crate::multi::extra(editor);
        carets.retain(|range| !crate::fold::hidden_by_fold(editor, range.end));
        if carets.is_empty() {
            return;
        }
        for range in &carets {
            if range.is_empty() {
                continue;
            }
            paint::text_selection().colorWithAlphaComponent(0.4).setFill();
            for rect in super::multi::rects(editor, range.clone()) {
                NSBezierPath::fillRect(rect);
            }
        }
        editor.insertionPointColor().setFill();
        for range in &carets {
            if let Some(rect) = ide_ui_common::text_view::rect_of(editor, range.end..range.end) {
                NSBezierPath::fillRect(NSRect::new(rect.origin, NSSize::new(1.5, rect.size.height)));
            }
        }
    }
}
