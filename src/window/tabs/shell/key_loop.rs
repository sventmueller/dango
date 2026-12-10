//! The window of a tab, which makes its key view loop only when the keyboard moves between controls.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::NSRect;

pub(crate) struct Ivars {
    stale_loop: Cell<bool>,
}

define_class!(
    // SAFETY: NSWindow has no subclassing requirements and `TabShell` does not implement Drop.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETabShell"]
    #[ivars = Ivars]
    pub(crate) struct TabShell;

    impl TabShell {
        /// AppKit lays out the window's whole view tree for the loop on every switch of tabs, as the tab bar and the
        /// sidebar move into the window that comes; only keyboard navigation between controls needs the loop.
        #[unsafe(method(recalculateKeyViewLoop))]
        fn recalculate_key_view_loop(&self) {
            self.ivars().stale_loop.set(true);
        }

        #[unsafe(method(selectNextKeyView:))]
        fn select_next_key_view(&self, sender: Option<&AnyObject>) {
            self.fresh_loop();
            // SAFETY: The overridden method, which takes the sender and returns nothing.
            let () = unsafe { msg_send![super(self), selectNextKeyView: sender] };
        }

        #[unsafe(method(selectPreviousKeyView:))]
        fn select_previous_key_view(&self, sender: Option<&AnyObject>) {
            self.fresh_loop();
            // SAFETY: As above.
            let () = unsafe { msg_send![super(self), selectPreviousKeyView: sender] };
        }

        #[unsafe(method(selectKeyViewFollowingView:))]
        fn select_key_view_following(&self, view: Option<&NSView>) {
            self.fresh_loop();
            // SAFETY: The overridden method, which takes a view and returns nothing.
            let () = unsafe { msg_send![super(self), selectKeyViewFollowingView: view] };
        }

        #[unsafe(method(selectKeyViewPrecedingView:))]
        fn select_key_view_preceding(&self, view: Option<&NSView>) {
            self.fresh_loop();
            // SAFETY: As above.
            let () = unsafe { msg_send![super(self), selectKeyViewPrecedingView: view] };
        }
    }
);

impl TabShell {
    fn fresh_loop(&self) {
        if self.ivars().stale_loop.get() {
            self.ivars().stale_loop.set(false);
            // SAFETY: NSWindow's method, which takes and returns nothing.
            let () = unsafe { msg_send![super(self), recalculateKeyViewLoop] };
        }
    }
}

/// A new tab window at `rect` with `style`.
pub(super) fn make(mtm: MainThreadMarker, rect: NSRect, style: NSWindowStyleMask) -> Retained<NSWindow> {
    let this = TabShell::alloc(mtm).set_ivars(Ivars {
        stale_loop: Cell::new(true),
    });
    // SAFETY: NSWindow's designated initializer, called once on the newly allocated window of the main thread.
    let this: Retained<TabShell> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: rect,
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    Retained::into_super(this)
}
