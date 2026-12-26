//! The content of the Home and Lock Screen widget: what waits for the user or failed, then what works, written as
//! JSON into a keychain item the app shares with its widget extension, which then draws itself anew.

use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_companion::{Source, WidgetState, to_json};
use ide_product::{COMPANION_BUNDLE_ID, TEAM_ID};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CFDictionary, CFString, CFType};
use objc2_foundation::{NSData, NSMutableDictionary, NSString};
use objc2_security::{
    SecItemAdd, SecItemDelete, errSecItemNotFound, errSecSuccess, kSecAttrAccessGroup, kSecAttrAccessible,
    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAttrAccount, kSecAttrService, kSecClass,
    kSecClassGenericPassword, kSecValueData,
};

use crate::overview_model;

unsafe extern "C" {
    /// `WidgetCenter.shared.reloadAllTimelines()`, which only Swift can call, from `widget/Reload.swift`.
    fn dango_reload_widgets();
}

type Query = NSMutableDictionary<NSString, AnyObject>;

/// The status the keychain refused a change with.
struct Refused(i32);

/// What the widget is to show of `source`, as read now.
pub(crate) fn state(source: &dyn Source) -> WidgetState {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    overview_model::widget(source, at)
}

/// Hands `state` to the widget and has it draw itself anew, unless it already shows the same.
pub(crate) fn publish(state: &WidgetState, last: &mut Option<WidgetState>) {
    if overview_model::shows(last.as_ref(), state) {
        return;
    }
    if let Err(Refused(status)) = store(to_json(state).as_bytes()) {
        crate::diag::failed("writing the widget's content", &format!("keychain status {status}"));
        return;
    }
    *last = Some(state.clone());
    // SAFETY: the Swift function takes nothing and only asks WidgetKit to reload.
    unsafe { dango_reload_widgets() };
}

fn key(name: &CFString) -> &NSString {
    // SAFETY: CFString is toll-free bridged with NSString.
    unsafe { &*ptr::from_ref(name).cast::<NSString>() }
}

fn value(object: &CFType) -> &AnyObject {
    object.as_ref()
}

fn bridged(query: &Query) -> &CFDictionary {
    // SAFETY: NSDictionary is toll-free bridged with CFDictionary.
    unsafe { &*ptr::from_ref(query).cast::<CFDictionary>() }
}

/// The shared item: the widget extension reads the same service and account in the same access group.
fn query() -> Retained<Query> {
    let query = Query::new();
    let service = NSString::from_str(&format!("{COMPANION_BUNDLE_ID}.widget"));
    let account = NSString::from_str("state");
    let group = NSString::from_str(&format!("{TEAM_ID}.{COMPANION_BUNDLE_ID}.shared"));
    // SAFETY: the keys and values are immutable constants the Security framework exports.
    unsafe {
        query.insert(key(kSecClass), value(kSecClassGenericPassword));
        query.insert(key(kSecAttrService), &service);
        query.insert(key(kSecAttrAccount), &account);
        query.insert(key(kSecAttrAccessGroup), &group);
    }
    query
}

fn store(json: &[u8]) -> Result<(), Refused> {
    let found = query();
    // SAFETY: the query is a valid dictionary.
    let status = unsafe { SecItemDelete(bridged(&found)) };
    if status != errSecSuccess && status != errSecItemNotFound {
        return Err(Refused(status));
    }
    let item = query();
    let data = NSData::with_bytes(json);
    // SAFETY: the keys and values are immutable constants the Security framework exports.
    unsafe {
        item.insert(key(kSecValueData), &data);
        // The widget draws while the phone is locked.
        item.insert(
            key(kSecAttrAccessible),
            value(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly),
        );
    }
    // SAFETY: the attributes are a valid dictionary and no result is asked for.
    let status = unsafe { SecItemAdd(bridged(&item), ptr::null_mut()) };
    if status == errSecSuccess {
        Ok(())
    } else {
        Err(Refused(status))
    }
}
