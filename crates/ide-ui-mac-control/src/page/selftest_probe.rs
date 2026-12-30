//! What the self-test reads of the page.

use ide_mac_control::settings::MacControl;
use objc2::DefinedClass;

use super::ControlPage;

impl ControlPage {
    pub(crate) fn shown(&self) -> Option<MacControl> {
        self.ivars().shown.borrow().control.clone()
    }
}
