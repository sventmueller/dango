//! The self-test's hooks of `overlay.rs`.

use objc2_app_kit::{NSEventModifierFlags, NSEventType};

use super::*;

impl BlockOverlay {
    /// Clicks the middle of the first folded block's line of hidden lines through the hit test, as the mouse does;
    /// whether the click reached the overlay.
    fn click_folded_hint(&self) -> bool {
        let Some(chip) = self
            .ivars()
            .chips
            .borrow()
            .iter()
            .find(|chip| !chip.isHidden())
            .map(|chip| chip.frame())
        else {
            return false;
        };
        let middle = NSPoint::new(
            chip.origin.x + chip.size.width / 2.0,
            chip.origin.y + chip.size.height / 2.0,
        );
        let origin = self.frame().origin;
        let hit = self.hit(NSPoint::new(middle.x + origin.x, middle.y + origin.y));
        if !hit.is_some_and(|hit| std::ptr::eq(&*hit, self.as_ref())) {
            return false;
        }
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDown,
            self.convertPoint_toView(middle, None),
            NSEventModifierFlags::empty(),
            0.0,
            self.window().map_or(0, |window| window.windowNumber()),
            None,
            0,
            1,
            1.0,
        );
        event.is_some_and(|event| {
            self.clicked(&event);
            true
        })
    }

    fn offer_shown(&self) -> Option<String> {
        let button = &self.ivars().offer;
        (!button.isHidden()).then(|| button.title().to_string())
    }

    fn click_offer(&self) -> bool {
        let button = &self.ivars().offer;
        if button.isHidden() {
            return false;
        }
        // SAFETY: A click on the button sends its own action to its own target, on the main thread it lives on.
        unsafe { button.performClick(None) };
        true
    }
}

impl crate::TerminalView {
    /// Clicks the line of hidden lines of the first folded block, for the self-test; whether it was there to click.
    pub(crate) fn click_folded_hint(&self) -> bool {
        self.ivars()
            .blocks
            .overlay()
            .is_some_and(|overlay| overlay.click_folded_hint())
    }

    /// What the offer at a failed block says while it shows, for the self-test.
    pub(crate) fn offer_shown(&self) -> Option<String> {
        self.ivars().blocks.overlay().and_then(|overlay| overlay.offer_shown())
    }

    /// Clicks the offer at a failed block, for the self-test; whether it showed.
    pub(crate) fn click_offer(&self) -> bool {
        self.ivars()
            .blocks
            .overlay()
            .is_some_and(|overlay| overlay.click_offer())
    }
}
