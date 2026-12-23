//! What typing into a console's field does.

use ide_ui_common::workspace_host::TabId;
use objc2::DefinedClass;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSTextField;

use super::panel::DebugPanel;

impl DebugPanel {
    /// The expression typed into the console the field `sender` belongs to, evaluated in the paused frame.
    pub(crate) fn console_typed(&self, sender: Option<&AnyObject>) {
        let Some(field) = sender.and_then(|s| s.downcast_ref::<NSTextField>()) else {
            return;
        };
        let consoles = &self.ivars().consoles;
        let Some(console) = TabId::from_tag(field.tag()).and_then(|tab| consoles.of_tab(tab)) else {
            return;
        };
        let text = field.stringValue().to_string();
        let Some(expression) = console.ask(&text) else { return };
        let Some(session) = console.session.get() else { return };
        super::asks::evaluate(self, session, &expression);
    }

    /// ↑ (`older`) or ↓ in a console's field goes through what was asked; whether `field` is a console's.
    pub(crate) fn console_key(&self, field: &NSTextField, older: bool) -> bool {
        let console = self.ivars().consoles.of_field(field);
        if let Some(console) = &console {
            console.step_history(older);
        }
        console.is_some()
    }
}
