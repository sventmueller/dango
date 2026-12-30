//! The self-test's one way into the page.

use ide_mac_control::settings::MacControl;
use objc2::rc::Retained;
use objc2_app_kit::{NSControl, NSView};

use crate::ControlPage;

/// The page of the settings in `view`, found by the first control that sends its actions to it.
fn page(view: &NSView) -> Option<Retained<ControlPage>> {
    let target = view.downcast_ref::<NSControl>().and_then(|control| control.target());
    if let Some(page) = target.and_then(|target| target.downcast::<ControlPage>().ok()) {
        return Some(page);
    }
    view.subviews().iter().find_map(|part| page(&part))
}

/// How the use of the Mac stands as the page in `view` was told; none before.
pub fn control(view: &NSView) -> Option<MacControl> {
    page(view)?.shown()
}
