//! A row of a workspace list, whose selection stays grey whether or not the list has the keyboard focus.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSTableRowView;
use objc2_foundation::NSObjectProtocol;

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
