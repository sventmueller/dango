//! Following what a web view shows: its title, address, loading and where it can go, by key-value observing.

use std::ffi::c_void;

use objc2_foundation::{NSKeyValueObservingOptions, NSObject, NSObjectNSKeyValueObserverRegistration};
use objc2_web_kit::WKWebView;

use ide_ui_common::util::ns;

/// The properties of the web view the controls follow.
const OBSERVED: [&str; 5] = ["title", "URL", "loading", "canGoBack", "canGoForward"];

/// Tells these observations apart from those of an observer's superclass.
static OBSERVATION: u8 = 0;

/// The context `observer` gets with each change of what `follow` observes.
pub(crate) fn context() -> *mut c_void {
    std::ptr::addr_of!(OBSERVATION).cast_mut().cast()
}

/// Has `observer` hear of each change of `web` until `unfollow`, which must come before either goes.
pub(crate) fn follow(web: &WKWebView, observer: &NSObject) {
    for key in OBSERVED {
        // SAFETY: `unfollow` removes the observation first; the context marks it as this crate's.
        unsafe {
            web.addObserver_forKeyPath_options_context(
                observer,
                &ns(key),
                NSKeyValueObservingOptions::empty(),
                context(),
            );
        }
    }
}

pub(crate) fn unfollow(web: &WKWebView, observer: &NSObject) {
    for key in OBSERVED {
        // SAFETY: `follow` registered the observer for exactly these key paths with this context.
        unsafe { web.removeObserver_forKeyPath_context(observer, &ns(key), context()) };
    }
}
