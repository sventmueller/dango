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
