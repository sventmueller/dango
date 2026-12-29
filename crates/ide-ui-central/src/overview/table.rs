//! The overview's list, which opens the selected entry on Return as a double click does.

use ide_ui_common::util::guarded;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent, NSTableView};
use objc2_foundation::NSObjectProtocol;

/// The key codes of Return and of Enter on the number pad.
const RETURN_KEYS: [u16; 2] = [36, 76];

define_class!(
    // SAFETY: NSTableView has no subclassing requirements and `EntryTable` does not implement Drop.
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralEntryTable"]
    pub(super) struct EntryTable;

    unsafe impl NSObjectProtocol for EntryTable {}

    impl EntryTable {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let opened = guarded(false, || RETURN_KEYS.contains(&event.keyCode()) && self.open_selected());
            if !opened {
                // SAFETY: The superclass's implementation, with this method's signature.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

impl EntryTable {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<EntryTable> {
        // SAFETY: NSTableView's initializer, called once on the newly allocated object.
        let table: Retained<EntryTable> = unsafe { msg_send![EntryTable::alloc(mtm), init] };
        table.setFrame(ide_ui_common::style::START_FRAME);
        table
    }

    /// Sends the double action for the selected row; whether there is one.
    pub(super) fn open_selected(&self) -> bool {
        let (Some(target), Some(action)) = (self.target(), self.doubleAction()) else {
            return false;
        };
        let app = NSApplication::sharedApplication(self.mtm());
        // SAFETY: The double action takes the sender, as every action does, and its target answers it.
        self.selectedRow() >= 0 && unsafe { app.sendAction_to_from(action, Some(&target), Some(self)) }
    }
}
