//! A press that reaches a window tab after another tab of its group came to the front, as the second click of a double
//! click whose first opened a tab: the window server addressed it to the window under the pointer then, which has gone
//! behind and no longer holds the sidebar, so it goes to the tab in front. Its release is addressed to the same window
//! behind, where the view tracking the press in front never sees it and would take the release of the next click
//! instead, such as on a tab's close button; so the press gets its release in front at once and the late one is dropped.
//! The release of any other press stays, also when that press itself brought another tab to the front.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventType};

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

/// The release that ends `press`, a press `retargeted` moved to the tab in front, where it was pressed.
pub(super) fn release_of(press: &NSEvent) -> Option<Retained<NSEvent>> {
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseUp,
        press.locationInWindow(),
        press.modifierFlags(),
        press.timestamp(),
        press.windowNumber(),
        None,
        press.eventNumber(),
        press.clickCount(),
        0.0,
    )
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
