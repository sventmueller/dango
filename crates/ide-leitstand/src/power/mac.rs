//! The Mac's side of keeping awake and of the power source.

use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFRetained, CFString, CFType};
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

/// An `NSProcessInfo` activity that keeps the Mac awake until it drops.
pub(crate) struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Activity {
    /// Begins one with `reason`, which the system shows.
    pub(crate) fn begin(reason: &str) -> Activity {
        Activity(
            NSProcessInfo::processInfo()
                .beginActivityWithOptions_reason(NSActivityOptions::UserInitiated, &NSString::from_str(reason)),
        )
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        // SAFETY: The activity came from this process info's `beginActivityWithOptions` and ends only once, here.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}

// SAFETY: The declarations match IOKit's power source functions; both return a CFTypeRef or null, which
// `Option<NonNull<..>>` has the layout of.
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> Option<NonNull<CFType>>;
    fn IOPSGetProvidingPowerSourceType(snapshot: &CFType) -> Option<NonNull<CFString>>;
}

/// Whether the Mac runs on battery now; `None` when the power sources cannot be read.
pub(crate) fn on_battery() -> Option<bool> {
    // SAFETY: The function takes nothing and returns a snapshot the caller owns, or null; `CFRetained` takes over that
    // one reference and releases it once.
    let snapshot = unsafe { IOPSCopyPowerSourcesInfo().map(|snapshot| CFRetained::from_raw(snapshot)) }?;
    // SAFETY: `snapshot` is live; the string returned belongs to it and is read while `snapshot` is held.
    let kind = unsafe { IOPSGetProvidingPowerSourceType(&snapshot)?.as_ref() };
    Some(kind.to_string() == "Battery Power")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_activity_begins_and_ends_when_it_drops() {
        let first = Activity::begin("Leitstand test");
        let second = Activity::begin("Leitstand test");
        drop(first);
        drop(second);
    }

    #[test]
    fn the_power_source_reads_the_same_twice() {
        assert_eq!(on_battery(), on_battery());
    }
}
