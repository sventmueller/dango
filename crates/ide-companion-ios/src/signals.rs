//! The notifications inside the app that its screens reload on, and what a push of iCloud tells them.

use ide_cloud::record_of_push;
use objc2_foundation::{NSDictionary, NSNotificationCenter, NSString};

use crate::arrivals::Pushed;

/// The notification the screens reload on: a push, or the app coming to the front.
pub(crate) const CHANGED: &str = "IDECompanionChanged";
/// The scene came to the front, after which screens restart the polls they stopped while it was away.
pub(crate) const BECAME_ACTIVE: &str = "IDECompanionBecameActive";
/// A refresh of just the workspace list: periodic, or a push about a Mac's snapshot.
pub(crate) const REFRESH_MACS: &str = "IDECompanionRefreshMacs";
/// A push about a Mac's snapshot, whose record name is the notification's object.
pub(crate) const MAC_PUSHED: &str = "IDECompanionMacPushed";
/// A push about a thread record, whose name is the notification's object.
pub(crate) const THREAD_PUSHED: &str = "IDECompanionThreadPushed";

/// The central workspace the app holds may read differently now.
pub(crate) const HUB_CHANGED: &str = "IDECompanionHubChanged";

pub(crate) fn hub_changed() {
    post(HUB_CHANGED);
}

/// Tells the screens to reload.
pub(crate) fn announce() {
    post(CHANGED);
}

/// Tells the screens the app came to the front.
pub(crate) fn became_active() {
    post(BECAME_ACTIVE);
}

pub(crate) fn refresh_macs() {
    post(REFRESH_MACS);
}

/// Tells the screens what push `user_info` is about, so each reads only what changed: a Mac's snapshot the list, by
/// its name, a thread record its screen; the notices and pings have their own ways, and a push of no record reloads
/// all.
pub(crate) fn pushed(user_info: &NSDictionary) {
    let record = record_of_push(user_info);
    match (Pushed::about(record.as_deref()), record) {
        (Pushed::Mac, Some(record)) => post_record(MAC_PUSHED, &record),
        (Pushed::Thread, Some(record)) => post_record(THREAD_PUSHED, &record),
        (Pushed::All, _) => announce(),
        (Pushed::Mac | Pushed::Thread | Pushed::Nothing, _) => {}
    }
}

fn post_record(name: &str, record: &str) {
    let record = NSString::from_str(record);
    // SAFETY: posting a named notification with a string object and without user info has no further requirements.
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(name), Some(&record));
    }
}

fn post(name: &str) {
    // SAFETY: posting a named notification without object or user info has no further requirements.
    unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(name), None) };
}
