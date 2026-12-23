//! Handing the iPhones the servers this Mac is connected to (E304): per server, the Mac registers each iPhone the user
//! let in (`phones`, `ask`) by the public key it left in iCloud and leaves in an `Access` record where the server is
//! and which certificate it shows, from which the iPhone takes the server into its list and then reaches it directly
//! over the tailnet, without a pairing code (docs/phase-32.md, E466). An iPhone gets one device per server, so one the
//! user revoked stays revoked.
//!
//! What a server's machine says is taken only for the server this Mac is connected to itself: the Mac names it, pins the
//! certificate, and hands on no address outside the tailnet and private networks (E465, E500) and no prefix of another server's ids.

mod ask;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

use std::cell::{Cell, RefCell};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ide_cloud::{Cloud, Priority};
use ide_companion::{GRANT_FIELD, GRANT_TYPE};
use ide_core::settings::{Settings, State};
pub(super) use ide_grant::Own;
pub(crate) use ide_grant::PHONES;
use ide_grant::{Asked, Found, LOOK_UP, Outcome, Phones, REMOVED, Way, change_removed, hand_on, held, settled};
use ide_remote::Connection;
use ide_server::Client;

use crate::context::AppContext;
use crate::leitstand::Back;

/// How often the Mac looks for iPhones that came, as nothing tells it when one leaves its key.
const LOOK: Duration = Duration::from_secs(2 * 60);

/// The servers this Mac is connected to and the look at what the iPhones lack there.
#[derive(Default)]
pub(crate) struct Looks {
    ways: RefCell<Vec<Way>>,
    running: Cell<bool>,
    /// Something changed while a look ran, so another one follows.
    again: Cell<bool>,
    /// The next look by the clock is due.
    timed: Cell<bool>,
    /// The user is being asked about an iPhone.
    asking: Cell<bool>,
    /// The iPhones the user is still to be asked about, one after the other.
    pending: RefCell<Vec<Asked>>,
}

/// Hands the iPhones this Mac's own server, reached through `client`, known by the computer's name `name`.
pub(super) fn local(cx: &AppContext, client: &Arc<Client>, name: String) {
    reached(cx, Way::local(client, name));
}

/// Hands the iPhones the server of a remote host, reached through `connection` and known as `own`.
pub(super) fn remote(back: &Back, connection: &Arc<Connection>, own: Own) {
    let way = Way::remote(connection, own);
    let back = back.clone();
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| reached(cx, way));
    });
}

/// Takes `way` for the one to its server and looks what the iPhones lack.
fn reached(cx: &AppContext, way: Way) {
    if !super::entitled() {
        return;
    }
    {
        let mut ways = cx.iphones().ways.borrow_mut();
        ways.retain(|known| known.is_open() && !known.is_replaced_by(&way));
        ways.push(way);
    }
    look(cx);
}

/// Looks now what the iPhones lack at every server this Mac is connected to, and again every [`LOOK`].
pub(super) fn look(cx: &AppContext) {
    let looks = cx.iphones();
    looks.ways.borrow_mut().retain(Way::is_open);
    if looks.ways.borrow().is_empty() {
        return;
    }
    if !looks.timed.replace(true) {
        let back = cx.back();
        ide_core::main_thread::main_after(LOOK, move || {
            back.with(|cx| {
                cx.iphones().timed.set(false);
                look(cx);
            });
        });
    }
    let settings = Settings::load_user();
    // A damaged file knows no iPhones, and its first look would take whoever iCloud names for known.
    if !settings.get(&super::ENABLED) || !settings.problems().is_empty() {
        return;
    }
    if looks.running.replace(true) {
        looks.again.set(true);
        return;
    }
    let (ways, phones, back) = (looks.ways.borrow().clone(), settings.get(&PHONES), cx.back());
    let removed = State::load_user().get(&REMOVED);
    let cloud = Cloud::new(ide_product::ICLOUD_CONTAINER).at(Priority::Control);
    let then = cloud.clone();
    cloud.query(GRANT_TYPE, &[GRANT_FIELD], move |found| {
        let now = seconds();
        let found = match held(found) {
            Ok(records) => Found::of(records, now),
            Err(why) => {
                ide_core::diag::report("reading what the iPhone may reach directly", why);
                return ended(&back, None);
            }
        };
        ide_core::thread::detach_or_run("making a device for the iPhone", move || {
            let look_up = |records: &[String]| published(&then, records);
            let mac = ide_ui_companion::host_id();
            let mut outcome = hand_on(
                &ways,
                &removed,
                found,
                phones,
                (now, mac.as_deref()),
                &Way::make,
                look_up,
            );
            let kept = settled(
                &outcome.changes,
                |(record, _)| record,
                "handing the iPhone a server",
                |(record, text), done| then.save_secret(GRANT_TYPE, record, GRANT_FIELD, text, done),
            );
            outcome.forget_unkept(&kept);
            let deleted = settled(
                &outcome.gone,
                String::as_str,
                "taking back a server from the iPhone",
                |record, done| then.delete(record, done),
            );
            let removed = outcome.done_with(removed, &deleted);
            ended(&back, Some((outcome, removed)));
        });
    });
}

/// Which of the snapshots `records` iCloud holds; blocks, and `None` when it does not say.
fn published(cloud: &Cloud, records: &[String]) -> Option<Vec<String>> {
    let (told, heard) = mpsc::channel();
    cloud.fetch_all(records, &[], move |found| {
        let _ = told.send(found.map(|found| found.into_iter().map(|(name, _)| name).collect()));
    });
    match heard.recv_timeout(LOOK_UP).ok()? {
        Ok(names) => Some(names),
        Err(why) => {
            ide_core::diag::report("reading which Macs the iPhone knows", why);
            None
        }
    }
}

/// Takes in what a look came to and the removed servers whose records went, `None` when it could not read iCloud, and
/// asks about an iPhone nobody here knows.
fn ended(back: &Back, outcome: Option<(Outcome, Vec<String>)>) {
    let back = back.clone();
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| {
            let looks = cx.iphones();
            looks.running.set(false);
            if let Some((outcome, removed)) = outcome {
                change_removed(&mut State::load_user(), |names| {
                    names.retain(|name| !removed.contains(name))
                });
                take_in(cx, outcome);
            }
            if looks.again.replace(false) {
                look(cx);
            }
        });
    });
}

fn take_in(cx: &AppContext, outcome: Outcome) {
    let looks = cx.iphones();
    for way in looks.ways.borrow_mut().iter_mut() {
        way.note(&outcome.answered);
    }
    let mut next = None;
    change(cx, |phones| {
        next = outcome.take_into(phones, &mut looks.pending.borrow_mut(), seconds());
    });
    if let Some(asked) = next {
        ask::ask(cx, asked);
    }
}

/// Keeps what `change` makes of the iPhones this Mac knows, and shows it in the settings.
fn change(cx: &AppContext, change: impl FnOnce(&mut Phones)) {
    let mut settings = Settings::load_user();
    let before = settings.get(&PHONES);
    let mut phones = before.clone();
    change(&mut phones);
    if phones == before {
        return;
    }
    ide_ui_common::unsaved::kept("keeping which iPhones may connect", settings.set(&PHONES, &phones));
    crate::server_link::network::show(cx);
}

/// The id, the name and the start of the key of each iPhone the user refused, for the settings.
pub(crate) fn refused() -> Vec<(String, String, String)> {
    Settings::load_user().get(&PHONES).refused()
}

/// Lets the iPhone `phone` in, which the settings list as refused.
pub(crate) fn allow(cx: &AppContext, phone: &str) {
    change(cx, |phones| phones.allow(phone, seconds()));
    look(cx);
}

/// The user removed the server called `name`, which no iPhone is handed any longer unless this Mac is still connected
/// to it.
pub(crate) fn removed(cx: &AppContext, name: &str) {
    if !super::entitled() {
        return;
    }
    change_removed(&mut State::load_user(), |names| {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    });
    look(cx);
}

/// The server called `name` is gone from its machine, so no way leads to it, and no iPhone is handed it any longer.
pub(crate) fn uninstalled(cx: &AppContext, name: &str) {
    cx.iphones().ways.borrow_mut().retain(|way| !way.leads_to(name));
    removed(cx, name);
}

/// The user took the access of `device` at this Mac's server; the settings list the iPhone it belongs to as refused.
pub(crate) fn revoked(cx: &AppContext, device: &str) {
    change(cx, |phones| phones.revoked(device));
}

/// Seconds since 1970.
fn seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_without_the_iphone_entitlement_hands_on_no_server() {
        assert!(
            !super::super::entitled(),
            "a test binary carries no provisioning profile"
        );
    }

    #[test]
    fn a_question_without_a_window_to_show_it_on_is_asked_at_the_next_look() {
        let cx = AppContext::default();
        let asked = Asked {
            phone: "p".into(),
            public: "spki-sha256:00".into(),
            name: "iPhone".into(),
        };
        ask::ask(&cx, asked.clone());
        assert!(!cx.iphones().asking.get());
        cx.iphones().asking.set(true);
        ask::ask(&cx, asked);
        assert!(cx.iphones().asking.get(), "one question at a time");
    }
}
