//! "Ablage ▸ Neue Automation aus Vorlage …", greyed out while no window with a folder is in front.

use std::rc::{Rc, Weak};

use ide_ui_common::util::{guarded, item, set_target};
use ide_ui_common::workbench::Panels;
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use crate::panel::AutomationPanel;
use crate::state::State;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Commands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAutomationCommands"]
    #[ivars = Weak<State>]
    pub(crate) struct Commands;

    unsafe impl NSObjectProtocol for Commands {}

    impl Commands {
        #[unsafe(method(ideAutomationMenuTemplate:))]
        fn template(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(panel) = self.front() {
                    panel.add_from_template();
                }
            });
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, _item: &NSMenuItem) -> bool {
            guarded(false, || self.front().is_some())
        }
    }
);

impl Commands {
    pub(crate) fn new(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Commands> {
        let this = Commands::alloc(mtm).set_ivars(Rc::downgrade(state));
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The panel of the window in front.
    fn front(&self) -> Option<Retained<AutomationPanel>> {
        let state = self.ivars().upgrade()?;
        let window = Workspace::frontmost()?;
        window.parts_ready();
        state.panel_of(window)
    }
}

pub(crate) fn items(mtm: MainThreadMarker, target: &NSObject) -> Vec<Retained<NSMenuItem>> {
    let entry = item(
        mtm,
        t("Neue Automation aus Vorlage …"),
        Some(sel!(ideAutomationMenuTemplate:)),
        "",
    );
    set_target(&entry, target);
    vec![entry]
}
