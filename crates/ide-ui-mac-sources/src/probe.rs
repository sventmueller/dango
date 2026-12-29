//! The self-test's one way into the page and the sheet.

use ide_mac_sources::settings::MacSources;
use objc2::rc::Retained;
use objc2_app_kit::{NSControl, NSView, NSWindow};

use crate::SourcesPage;

/// The page of the settings in `view`, found by the first control that sends its actions to it.
fn page(view: &NSView) -> Option<Retained<SourcesPage>> {
    let target = view.downcast_ref::<NSControl>().and_then(|control| control.target());
    if let Some(page) = target.and_then(|target| target.downcast::<SourcesPage>().ok()) {
        return Some(page);
    }
    view.subviews().iter().find_map(|part| page(&part))
}

/// How the sources stand as the page in `view` was told; none before.
pub fn sources(view: &NSView) -> Option<MacSources> {
    page(view)?.shown()
}

/// Writes `text` into the draft that the sheet `window` shows; whether it shows one.
pub fn write_draft(window: &NSWindow, text: &str) -> bool {
    crate::sheet::selftest_probe::write(window, text)
}
