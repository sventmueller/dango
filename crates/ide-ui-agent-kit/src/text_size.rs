//! The size of the agent tab's text, which the user chooses in the settings; the timeline, the composer and the
//! status line take every size of their text from it.

use std::cell::Cell;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_ui_common::style::BODY;
use ide_ui_common::ui_size::{Aspect, keep_on};
use ide_ui_common::util::{Observation, guarded, ns, observe};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, Message};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol};

/// The size of running text in the agent tabs until the app sets the user's, in points.
pub const CHAT_FONT_SIZE: f64 = BODY;

/// The smallest size the settings offer.
pub const CHAT_FONT_MIN: f64 = 10.0;
/// The largest size the settings offer.
pub const CHAT_FONT_MAX: f64 = 24.0;

/// The notification that tells the open agent tabs that the text size changed.
const CHANGED: &str = "IDEAgentTextSizeChanged";

thread_local! {
    static SIZE: Cell<f64> = const { Cell::new(BODY) };
}

/// The text size of the agent tabs; the default until the app sets the user's, as in unit tests.
pub fn current() -> f64 {
    SIZE.with(Cell::get)
}

/// Shows the agent tabs' text at `size` points, as the settings have it; the app calls it as it starts.
pub fn set_text_size(size: f64) {
    let size = valid(size);
    if SIZE.with(|shown| shown.replace(size)) != size {
        // SAFETY: The app's own notification, posted without an object.
        unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(&ns(CHANGED), None) };
    }
}

/// Has `changed` run on every change of the text size while the observer lives; its owner removes the observer as it
/// goes.
pub fn follow(changed: impl Fn() + 'static) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        guarded((), &changed);
    });
    // SAFETY: The block's owner holds what it changes weakly, so it does nothing once that is gone; it runs on the
    // main thread, where the app posts the notification.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(&ns(CHANGED)),
            None,
            None,
            &block,
        )
    }
}

/// Has `changed` run on every change of the text size until the observation is dropped.
pub fn watch(mtm: MainThreadMarker, changed: impl Fn() + 'static) -> Observation {
    observe(mtm, &ns(CHANGED), None, move |_| changed())
}

/// Runs `apply` on `owner` now and again on every change of the text size while `owner` lives, in place of what `owner`
/// followed for `aspect` before.
pub fn keep<T: Message + 'static>(owner: &T, aspect: Aspect, apply: impl Fn(&T) + 'static) {
    keep_on(owner, aspect, CHANGED, apply);
}

/// `size`, or the default where a hand-edited settings file holds something the agent tab cannot show.
fn valid(size: f64) -> f64 {
    if size.is_finite() {
        size.clamp(CHAT_FONT_MIN, CHAT_FONT_MAX)
    } else {
        BODY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_outside_the_settings_range_is_brought_into_it() {
        assert_eq!(valid(14.0), 14.0);
        assert_eq!(valid(2.0), CHAT_FONT_MIN);
        assert_eq!(valid(400.0), CHAT_FONT_MAX);
        assert_eq!(valid(f64::NAN), BODY);
    }
}
