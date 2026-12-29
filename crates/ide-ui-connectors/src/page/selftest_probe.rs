//! What the self-test does with the page of connectors.

use ide_connectors::wire::{Connected, Hold};
use objc2::DefinedClass;
use objc2_app_kit::NSControl;

use super::ConnectorsPage;

impl ConnectorsPage {
    pub(crate) fn show_connected(&self, connected: Connected) {
        self.ivars().shown.borrow_mut().looked = Some(connected);
        self.draw();
    }

    /// Shows the connection of `control`, or the one whose own view shows, as one that `hold` holds back, until the page
    /// reads the server again; whether there is one.
    pub(crate) fn show_hold(&self, control: &NSControl, hold: Option<Hold>) -> bool {
        let id = self
            .looked_id()
            .or_else(|| self.listed(Some(control)).map(|listed| listed.id));
        {
            let mut shown = self.ivars().shown.borrow_mut();
            if let Some(looked) = shown.looked.as_mut() {
                looked.listed.hold.clone_from(&hold);
            }
            let listed = shown.list.iter_mut().flat_map(|list| list.connections.iter_mut());
            for listed in listed.filter(|listed| Some(&listed.id) == id.as_ref()) {
                listed.hold.clone_from(&hold);
            }
        }
        self.draw();
        id.is_some()
    }
}
