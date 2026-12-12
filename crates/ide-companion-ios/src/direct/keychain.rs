//! The servers the iPhone paired with, their keys among them, in the iPhone's keychain: one generic password of this
//! device only, readable after the first unlock, holding the list as JSON.

use super::Server;
use std::ptr;

use ide_product::COMPANION_BUNDLE_ID;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use objc2_foundation::{NSData, NSMutableDictionary, NSString};
use objc2_security::{
    SecItemAdd, SecItemCopyMatching, SecItemDelete, errSecItemNotFound, errSecSuccess, kSecAttrAccessible,
    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAttrAccount, kSecAttrService, kSecClass,
    kSecClassGenericPassword, kSecMatchLimit, kSecMatchLimitOne, kSecReturnData, kSecValueData,
};

const ACCOUNT: &str = "servers";

type Query = NSMutableDictionary<NSString, AnyObject>;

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

/// The item's identity: the class, the companion's service and the one account.
fn query() -> Retained<Query> {
    let query = Query::new();
    let service = NSString::from_str(&format!("{COMPANION_BUNDLE_ID}.servers"));
    let account = NSString::from_str(ACCOUNT);
    // SAFETY: the keys and values are immutable constants the Security framework exports.
    unsafe {
        query.insert(key(kSecClass), value(kSecClassGenericPassword));
        query.insert(key(kSecAttrService), &service);
        query.insert(key(kSecAttrAccount), &account);
    }
    query
}

/// The stored text, `None` when there is none.
fn load_text() -> Option<String> {
    let query = query();
    // SAFETY: the keys and values are immutable constants the Security framework exports.
    unsafe {
        query.insert(key(kSecReturnData), value(CFBoolean::new(true)));
        query.insert(key(kSecMatchLimit), value(kSecMatchLimitOne));
    }
    let mut found: *const CFType = ptr::null();
    // SAFETY: the query is a valid dictionary and `found` receives a +1 reference or stays null.
    let status = unsafe { SecItemCopyMatching(bridged(&query), &raw mut found) };
    if status != errSecSuccess || found.is_null() {
        return None;
    }
    // SAFETY: with kSecReturnData and one match the result is an owned CFData, toll-free bridged with NSData.
    let data = unsafe { Retained::from_raw(found.cast_mut().cast::<NSData>()) }?;
    String::from_utf8(data.to_vec()).ok().filter(|k| !k.is_empty())
}

/// Replaces the stored text with `secret`.
fn save_text(secret: &str) -> Result<(), String> {
    delete()?;
    let query = query();
    let data = NSData::with_bytes(secret.as_bytes());
    // SAFETY: the keys and values are immutable constants the Security framework exports.
    unsafe {
        query.insert(key(kSecValueData), &data);
        query.insert(
            key(kSecAttrAccessible),
            value(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly),
        );
    }
    // SAFETY: the attributes are a valid dictionary and no result is asked for.
    let status = unsafe { SecItemAdd(bridged(&query), ptr::null_mut()) };
    if status == errSecSuccess {
        Ok(())
    } else {
        Err(format!("keychain status {status}"))
    }
}

/// Removes the stored text; a missing one is no error.
fn delete() -> Result<(), String> {
    let query = query();
    // SAFETY: the query is a valid dictionary.
    let status = unsafe { SecItemDelete(bridged(&query)) };
    if status == errSecSuccess || status == errSecItemNotFound {
        Ok(())
    } else {
        Err(format!("keychain status {status}"))
    }
}

/// The paired servers.
pub(crate) fn load() -> Vec<Server> {
    load_text()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Keeps `servers` in place of the stored list.
pub(crate) fn save(servers: &[Server]) -> Result<(), String> {
    let text = serde_json::to_string(servers).map_err(|error| error.to_string())?;
    save_text(&text)
}
