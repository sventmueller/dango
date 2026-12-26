//! The servers the iPhone paired with, their keys among them, and who it is to others ([`Identity`]), in the iPhone's
//! keychain: a generic password each, of this device only, readable after the first unlock, holding JSON.

use std::io;
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ide_wire_net::dial::Keyring;
use ide_wire_net::{Credentials, Fingerprint};

use super::Server;
use super::identity::Identity;
use super::ids::Ids;
use super::stored::{self, Pairings, Store};

use ide_product::COMPANION_BUNDLE_ID;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use objc2_foundation::{NSData, NSMutableDictionary, NSString};
use objc2_security::{
    SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate, errSecItemNotFound, errSecSuccess,
    kSecAttrAccessible, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAttrAccount, kSecAttrService, kSecClass,
    kSecClassGenericPassword, kSecMatchLimit, kSecMatchLimitOne, kSecReturnData, kSecValueData,
};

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

/// The item's identity: the class, the companion's service and the `account`.
fn query(account: &str) -> Retained<Query> {
    let query = Query::new();
    let service = NSString::from_str(&format!("{COMPANION_BUNDLE_ID}.servers"));
    let account = NSString::from_str(account);
    // SAFETY: the keys and values are immutable constants the Security framework exports.
    unsafe {
        query.insert(key(kSecClass), value(kSecClassGenericPassword));
        query.insert(key(kSecAttrService), &service);
        query.insert(key(kSecAttrAccount), &account);
    }
    query
}

struct Keychain;

/// Held over a whole change, and apart from the routes, which the main thread asks for and must not wait here.
static CHANGES: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    CHANGES.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Store for Keychain {
    /// An error also before the first unlock.
    fn load(&self, account: &str) -> io::Result<Option<Vec<u8>>> {
        let query = query(account);
        // SAFETY: the keys and values are immutable constants the Security framework exports.
        unsafe {
            query.insert(key(kSecReturnData), value(CFBoolean::new(true)));
            query.insert(key(kSecMatchLimit), value(kSecMatchLimitOne));
        }
        let mut found: *const CFType = ptr::null();
        // SAFETY: the query is a valid dictionary and `found` receives a +1 reference or stays null.
        let status = unsafe { SecItemCopyMatching(bridged(&query), &raw mut found) };
        if status == errSecItemNotFound {
            return Ok(None);
        }
        if status != errSecSuccess || found.is_null() {
            return Err(io::Error::other(format!("keychain status {status}")));
        }
        // SAFETY: with kSecReturnData and one match the result is an owned CFData, toll-free bridged with NSData.
        let data = unsafe { Retained::from_raw(found.cast_mut().cast::<NSData>()) };
        Ok(data.map(|data| data.to_vec()).filter(|data| !data.is_empty()))
    }

    fn save(&self, account: &str, data: &[u8]) -> io::Result<()> {
        let attributes = Query::new();
        let data = NSData::with_bytes(data);
        // SAFETY: the keys and values are immutable constants the Security framework exports.
        unsafe {
            attributes.insert(key(kSecValueData), &data);
            attributes.insert(
                key(kSecAttrAccessible),
                value(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly),
            );
        }
        let query = query(account);
        // SAFETY: both are valid dictionaries.
        let mut status = unsafe { SecItemUpdate(bridged(&query), bridged(&attributes)) };
        if status == errSecItemNotFound {
            query.addEntriesFromDictionary(&attributes);
            // SAFETY: the attributes are a valid dictionary and no result is asked for.
            status = unsafe { SecItemAdd(bridged(&query), ptr::null_mut()) };
        }
        done(status)
    }

    fn clear(&self, account: &str) -> io::Result<()> {
        // SAFETY: the query is a valid dictionary.
        let status = unsafe { SecItemDelete(bridged(&query(account))) };
        if status == errSecItemNotFound {
            Ok(())
        } else {
            done(status)
        }
    }
}

fn done(status: i32) -> io::Result<()> {
    if status == errSecSuccess {
        Ok(())
    } else {
        Err(io::Error::other(format!("keychain status {status}")))
    }
}

pub(crate) fn load() -> io::Result<Vec<Server>> {
    let _one_at_a_time = one_at_a_time();
    stored::servers(&Keychain)
}

/// The stored servers, and whether others were lost with damaged data.
pub(super) fn pairings() -> io::Result<Pairings> {
    let _one_at_a_time = one_at_a_time();
    stored::pairings(&Keychain)
}

/// The user heard that servers were lost, or `paired` one again by hand, as [`stored::heard`] has it.
pub(super) fn heard(paired: bool) -> io::Result<bool> {
    let _one_at_a_time = one_at_a_time();
    stored::heard(&Keychain, paired)
}

/// Keeps what `change` makes of the stored servers, unless that is `None`; whether it made anything. One change at a
/// time, as the connections move their keys on threads of their own. It waits for the keychain, so not on the main thread.
pub(super) fn change(change: impl FnOnce(&[Server]) -> Option<Vec<Server>>) -> io::Result<bool> {
    let _one_at_a_time = one_at_a_time();
    stored::change(&Keychain, change)
}

/// What iCloud said of the servers' ids when it was last read.
pub(super) fn ids() -> io::Result<Ids> {
    let _one_at_a_time = one_at_a_time();
    stored::ids(&Keychain)
}

/// Keeps what `change` makes of the stored [`ids`], and gives them if that is something new.
pub(super) fn change_ids(change: impl FnOnce(&Ids) -> Ids) -> io::Result<Option<Ids>> {
    let _one_at_a_time = one_at_a_time();
    stored::change_ids(&Keychain, change)
}

/// This iPhone's identity at `now`, as [`stored::identity`] has it.
pub(super) fn identity(now: u64, refused: &[Fingerprint]) -> io::Result<Identity> {
    let _one_at_a_time = one_at_a_time();
    stored::identity(&Keychain, now, refused)
}

/// The credentials for the server with this certificate.
pub(super) struct Kept(pub(super) Fingerprint);

impl Keyring for Kept {
    fn read(&self) -> Option<Credentials> {
        (super::saved().ok()?.into_iter())
            .find(|server| server.credentials.fingerprint == self.0)
            .map(|server| server.credentials)
    }

    fn replace(&self, before: &Credentials, after: &Credentials) -> io::Result<bool> {
        change(|servers| super::known::with_credentials(servers, before, after))
    }
}
