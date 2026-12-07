//! A press that reaches a window tab after another tab of its group came to the front, as the second click of a double
//! click whose first opened a tab: the window server addressed it to the window under the pointer then, which has gone
//! behind and no longer holds the sidebar, so it goes to the tab in front.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSEvent;

/// `event` addressed to the tab in front of its window's group; none for a press on the window that shows.
pub(super) fn retargeted(event: &NSEvent) -> Option<Retained<NSEvent>> {
    let window = event.window(MainThreadMarker::new()?)?;
    let front = window.tabGroup()?.selectedWindow()?;
    if std::ptr::eq(&*front, &*window) {
        return None;
    }
    let screen = window.convertPointToScreen(event.locationInWindow());
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        event.r#type(),
        front.convertPointFromScreen(screen),
        event.modifierFlags(),
        event.timestamp(),
        front.windowNumber(),
        None,
        event.eventNumber(),
        event.clickCount(),
        event.pressure(),
    )
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
