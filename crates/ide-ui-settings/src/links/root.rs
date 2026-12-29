//! The view the boxes stand in, which tells the section when it shows.

use ide_ui_common::build;
use ide_ui_common::util::guarded;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::NSObjectProtocol;

use super::LinksSection;

define_class!(
    // SAFETY: NSView has no subclassing requirements and `LinksRoot` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerLinksRoot"]
    #[ivars = Weak<LinksSection>]
    struct LinksRoot;

    unsafe impl NSObjectProtocol for LinksRoot {}

    impl LinksRoot {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn moved_to_window(&self) {
            // SAFETY: The overridden method, which takes no arguments.
            let _: () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            guarded((), || self.appeared());
        }

        #[unsafe(method(viewDidUnhide))]
        fn unhidden(&self) {
            // SAFETY: As above.
            let _: () = unsafe { msg_send![super(self), viewDidUnhide] };
            guarded((), || self.appeared());
        }
    }
);

impl LinksRoot {
    fn appeared(&self) {
        if self.window().is_some()
            && !self.isHiddenOrHasHiddenAncestor()
            && let Some(section) = self.ivars().load()
        {
            section.read();
        }
    }
}

/// The empty view for what `section` shows, which it has read when it comes into view.
pub(super) fn root(section: &LinksSection) -> Retained<NSView> {
    let this = LinksRoot::alloc(section.mtm()).set_ivars(Weak::from(section));
    // SAFETY: NSView's plain initializer, called once on the newly allocated view.
    let root: Retained<LinksRoot> = unsafe { msg_send![super(this), init] };
    build::fixed_width(&root, crate::form::WIDTH);
    root.into_super()
}
