//! What the view asks of AppKit for itself: hearing the mouse move, calls on a later turn of the run loop, and the
//! window's undo.

use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::runtime::Sel;
use objc2_app_kit::{NSTrackingArea, NSTrackingAreaOptions};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::EditorTextView;

impl EditorTextView {
    /// Hears the mouse move over the visible text while the window is key, for hover texts.
    pub(super) fn track_mouse(&self) {
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        let ours = self.trackingAreas().iter().any(|area| {
            area.options().contains(options) && area.owner().is_some_and(|o| std::ptr::eq(&*o, self.as_ref()))
        });
        if ours {
            return;
        }
        // SAFETY: The view owns the area and outlives it; AppKit holds the owner weakly.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
                options,
                Some(self),
                None,
            )
        };
        self.addTrackingArea(&area);
    }

    /// Runs `selector` on this view after `delay` seconds, replacing a request for it that has not run yet.
    pub(crate) fn later(&self, selector: Sel, delay: f64) {
        use objc2_foundation::NSObjectNSDelayedPerforming;
        let object: &objc2::runtime::NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the target until the call.
        unsafe {
            objc2::runtime::NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(object, selector, None);
            let modes = objc2_foundation::NSArray::from_slice(&[objc2_foundation::NSRunLoopCommonModes]);
            object.performSelector_withObject_afterDelay_inModes(selector, None, delay, &modes);
        }
    }

    /// Runs `selector` on this view on the next turn of the run loop, beside a request for it that has not run yet;
    /// cheaper than `later` for a caller that asks only once.
    pub(super) fn soon(&self, selector: Sel) {
        use objc2_foundation::NSObjectNSDelayedPerforming;
        let object: &objc2::runtime::NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the target until the call.
        unsafe {
            let modes = objc2_foundation::NSArray::from_slice(&[objc2_foundation::NSRunLoopCommonModes]);
            object.performSelector_withObject_afterDelay_inModes(selector, None, 0.0, &modes);
        }
    }

    /// Runs `f` on this view once the code that is running is done, for a part of the view that code has in use.
    pub(crate) fn once_free(&self, f: impl FnOnce(&EditorTextView) + Send + 'static) {
        let serial = self.ivars().serial;
        crate::util::main_soon(move || {
            if let Some(view) = crate::find_editor(serial) {
                f(&view);
            }
        });
    }

    /// Whether `item` can undo or redo, as the window says, with the title it gives the item; `None` for other items.
    pub(super) fn validate_undo(&self, item: &objc2_app_kit::NSMenuItem) -> Option<bool> {
        let action = item.action()?;
        if action != objc2::sel!(undo:) && action != objc2::sel!(redo:) {
            return None;
        }
        let window = self.window()?;
        // SAFETY: NSWindow validates the undo actions it answers, with the menu item as the one argument.
        Some(unsafe { objc2::msg_send![&*window, validateMenuItem: item] })
    }

    /// Hands `undo:` or `redo:` to the window, which undoes as it would without this view in the way, once what was
    /// typed at several carets is a closed step: the undo manager throws while a group of the top level is open.
    pub(super) fn window_undo(&self, action: Sel, sender: Option<&objc2::runtime::AnyObject>) {
        crate::multi::end_typing(self);
        let Some(window) = self.window() else { return };
        // SAFETY: NSWindow answers both actions, which return nothing, with the sender as their one argument.
        unsafe {
            if action == objc2::sel!(undo:) {
                let _: () = objc2::msg_send![&*window, undo: sender];
            } else {
                let _: () = objc2::msg_send![&*window, redo: sender];
            }
        }
    }
}

/// Runs `f` as the interval `name` on Instruments' Points of Interest track (SN-M1).
pub(crate) fn step(name: ide_core::signpost::Name, f: impl FnOnce()) {
    let _interval = ide_core::signpost::begin(name);
    f();
}
