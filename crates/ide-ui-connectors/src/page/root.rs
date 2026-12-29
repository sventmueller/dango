//! The page's outermost view, which tells the page when it comes into view: only then it asks the server.

use ide_ui_common::style::space;
use ide_ui_common::util::{guarded, pin_edges};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::NSObjectProtocol;

use super::ConnectorsPage;

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Root` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEConnectorsRoot"]
    #[ivars = Weak<ConnectorsPage>]
    struct Root;

    unsafe impl NSObjectProtocol for Root {}

    impl Root {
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

impl Root {
    fn appeared(&self) {
        if self.window().is_some()
            && !self.isHiddenOrHasHiddenAncestor()
            && let Some(page) = self.ivars().load()
        {
            page.appeared();
        }
    }
}

/// `head` above `body` in a view that tells `page` when it shows.
pub(super) fn root(page: &ConnectorsPage, head: &NSView, body: &NSView) -> Retained<NSView> {
    let mtm = page.mtm();
    let this = Root::alloc(mtm).set_ivars(Weak::from(page));
    // SAFETY: NSView's plain initializer, called once on the newly allocated view.
    let root: Retained<Root> = unsafe { msg_send![super(this), init] };
    let column = ide_ui_common::build::column(mtm, space::XXL, &[head, body]);
    root.addSubview(&column);
    pin_edges(&column, &root);
    root.into_super()
}
