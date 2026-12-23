//! The self-test's hooks of `stale_press.rs`.

use objc2_app_kit::{NSEventModifierFlags, NSEventType};
use objc2_foundation::NSPoint;

use super::*;
use crate::window::WindowController;

/// Where a press goes that the window server addressed to a window tab of `controller` behind the one in front, as
/// window numbers: the tab it was addressed to, the tab in front and where it went, if its release goes there too; and
/// whether a press on the tab in front stays there.
pub(crate) fn press_behind_front(controller: &WindowController) -> Option<(isize, isize, Option<isize>, bool)> {
    let front = controller.tabs().current()?.window().clone();
    let behind = controller
        .tabs()
        .ordered()
        .into_iter()
        .map(|tab| tab.window().clone())
        .find(|window| !std::ptr::eq(&**window, &*front))?;
    let press = |number: isize| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDown,
            NSPoint::new(20.0, 20.0),
            NSEventModifierFlags::empty(),
            0.0,
            number,
            None,
            0,
            1,
            1.0,
        )
    };
    let (addressed, on_front) = (press(behind.windowNumber())?, press(front.windowNumber())?);
    let moved = retargeted(&addressed).filter(|moved| {
        release_of(moved).is_some_and(|release| {
            release.r#type() == NSEventType::LeftMouseUp && release.windowNumber() == moved.windowNumber()
        })
    });
    let stays = retargeted(&on_front).is_none();
    Some((
        behind.windowNumber(),
        front.windowNumber(),
        moved.map(|event| event.windowNumber()),
        stays,
    ))
}
