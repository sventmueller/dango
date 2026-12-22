//! An activity that keeps App Nap off, which in a Mac app in the background stretches the timers to seconds and would
//! hold back what the iPhone waits for.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

/// An activity against App Nap while held.
#[derive(Default)]
pub(crate) struct Awake(RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>);

impl Awake {
    /// Holds the activity, named `reason`, while `awake`, and lets it go otherwise.
    pub(crate) fn set(&self, awake: bool, reason: &str) {
        let mut activity = self.0.borrow_mut();
        match (awake, activity.take()) {
            (true, None) => {
                let reason = NSString::from_str(reason);
                *activity =
                    Some(NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
                        &reason,
                    ));
            }
            (true, Some(held)) => *activity = Some(held),
            (false, Some(held)) => {
                // SAFETY: the activity came from this process info's `beginActivityWithOptions` and ends only once.
                unsafe { NSProcessInfo::processInfo().endActivity(&held) };
            }
            (false, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_activity_is_held_once_and_let_go_once() {
        let awake = Awake::default();
        awake.set(false, "");
        assert!(awake.0.borrow().is_none());
        awake.set(true, "Testing");
        let held = awake.0.borrow().as_ref().map(Retained::as_ptr);
        assert!(held.is_some());
        awake.set(true, "Testing again");
        assert_eq!(
            awake.0.borrow().as_ref().map(Retained::as_ptr),
            held,
            "a second hold keeps the first activity"
        );
        awake.set(false, "");
        assert!(awake.0.borrow().is_none());
    }
}
