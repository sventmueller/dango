//! The content of the Home and Lock Screen widget: what waits for the user or failed, then what works, written as
//! JSON into a keychain item the app shares with its widget extension, which then draws itself anew.

use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use ide_companion::{Attention, Source, WIDGET_ROWS, WidgetRow, WidgetState, attention, to_json, working};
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
use splat_i18n::{t, tf};

use crate::overview::{about_of, place_of, title_of};

unsafe extern "C" {
    /// `WidgetCenter.shared.reloadAllTimelines()`, which only Swift can call, from `widget/Reload.swift`.
    fn dango_reload_widgets();
}

type Query = NSMutableDictionary<NSString, AnyObject>;

/// The status the keychain refused a change with.
struct Refused(i32);

/// What `source` shows of what needs the user and what works, as the widget lays it out.
pub(crate) fn state(source: &dyn Source) -> WidgetState {
    let needs = attention(source);
    let works = working(source);
    let waiting = needs
        .iter()
        .filter(|item| item.status() == ide_companion::Status::Waiting)
        .count();
    let rows = needs.iter().chain(&works).take(WIDGET_ROWS).map(row).collect();
    WidgetState {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX)),
        waiting,
        working: works.len(),
        waiting_text: match waiting {
            0 => String::new(),
            1 => crate::appearance::lowercase_first(t("Wartet")),
            n => tf("{} warten", &[&n.to_string()]),
        },
        working_text: match works.len() {
            0 => String::new(),
            1 => crate::appearance::lowercase_first(t("Arbeitet")),
            n => tf("{} arbeiten", &[&n.to_string()]),
        },
        quiet_text: t("Nichts wartet, nichts arbeitet").to_owned(),
        rows,
    }
}

fn row(item: &Attention) -> WidgetRow {
    let open = match &item.session {
        Some(session) => format!("{}/{}", item.workspace.id, session.id),
        None => item.workspace.id.clone(),
    };
    WidgetRow {
        title: title_of(item),
        about: about_of(item),
        place: place_of(item),
        status: item.status(),
        open,
    }
}

/// Hands `state` to the widget and has it draw itself anew, unless it already shows the same.
pub(crate) fn publish(state: &WidgetState, last: &mut Option<WidgetState>) {
    let unchanged = last.as_ref().is_some_and(|shown| {
        WidgetState {
            at: state.at,
            ..shown.clone()
        } == *state
    });
    if unchanged {
        return;
    }
    if let Err(Refused(status)) = store(to_json(state).as_bytes()) {
        eprintln!("widget: the keychain refused its content with status {status}");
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
