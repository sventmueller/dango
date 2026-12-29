//! Which server has the central workspace now: each one the app is signed in at is asked as it comes and when it tells of
//! a change, and as long as none can be asked for its content, from time to time.

use std::rc::Rc;
use std::time::Duration;

use ide_servers::added::Reach;
use ide_ui_settings::model::links::{Place, Untold};
use ide_ui_settings::model::named::Named;
use ide_ui_settings::model::whereabouts::{Away, Contact, Contacts, Told, Whereabouts, away as words, find};
use ide_wire::capability::{CENTRAL, SERVERS};

use crate::window::AppContext;

type Key = Option<String>;

/// How long until the servers are asked again while the central workspace moves, holds or is out of reach.
const AGAIN: Duration = Duration::from_secs(10);

/// The server that is asked, this Mac's as `Some(None)`; none while no server the app knows has a working one.
pub(crate) fn server(cx: &AppContext) -> Option<Key> {
    cx.central().stands.borrow().key().cloned()
}

/// Whether no server told yet though this Mac's is there.
pub(crate) fn is_sought(cx: &AppContext) -> bool {
    *cx.central().stands.borrow() == Whereabouts::Unknown && cx.server().client().is_some()
}

/// What the server that has it is called after "auf"; none for this Mac's and where none can be asked.
pub(crate) fn server_name(cx: &AppContext) -> Option<String> {
    match &*cx.central().stands.borrow() {
        Whereabouts::At { key: Some(_), name } => Some(name.shown()),
        _ => None,
    }
}

fn client(cx: &AppContext, key: &Key) -> Option<std::sync::Arc<ide_server::Client>> {
    match key {
        Some(key) => cx.servers().client(key),
        None => cx.server().client(),
    }
}

/// How the app stands with the server `key`.
fn contact(cx: &AppContext, key: &Key) -> Contact {
    #[cfg(feature = "selftest")]
    if let Some(contact) = super::selftest_probe::contact(cx, key) {
        return contact;
    }
    let client = client(cx, key);
    let Some(added) = key else {
        return client.map_or(Contact::Lost(None), |_| Contact::Joined);
    };
    let is_refused = || cx.central().renewed.borrow().get(added) == Some(&true);
    match client {
        Some(client) if client.can(CENTRAL) || is_refused() => Contact::Joined,
        Some(_) => Contact::Joins,
        None => {
            let joins = cx.servers().sections().into_iter();
            let mut joins = joins.filter(|(server, reach, _)| server == added && *reach == Reach::Connecting);
            match joins.next() {
                Some(_) => Contact::Joins,
                None => Contact::Lost(cx.servers().mismatch(added)),
            }
        }
    }
}

/// Whether the server that has it is there and offers it.
pub(super) fn is_offered(cx: &AppContext) -> bool {
    let Some(key) = server(cx) else { return false };
    #[cfg(feature = "selftest")]
    if let Some(contact) = super::selftest_probe::contact(cx, &key) {
        return contact == Contact::Joined;
    }
    client(cx, &key).is_some_and(|client| client.can(CENTRAL))
}

/// Why the views show nothing of it now, for the user; none where they can, and while nobody told yet.
pub(crate) fn away(cx: &AppContext) -> Option<Away> {
    let state = cx.central();
    let stands = state.stands.borrow().clone();
    let own = Whereabouts::At {
        key: None,
        name: Named::ThisMac,
    };
    match &stands {
        Whereabouts::At { key, .. } => {
            let contact = Some(contact(cx, key)).filter(|contact| *contact != Contact::Joined);
            let contact = contact.or_else(|| state.away.get().then_some(Contact::Joins));
            words(&stands, contact.unwrap_or(Contact::Joined))
        }
        Whereabouts::Unknown if cx.server().client().is_none() => words(&own, Contact::Lost(None)),
        _ => words(&stands, Contact::Joined),
    }
}

/// Whether the user has the one that is asked switched on, by the last look.
pub(super) fn is_switched_on(cx: &AppContext) -> bool {
    let Some(key) = server(cx) else { return false };
    let told = cx.central().told.borrow();
    let here = told.get(&key).and_then(|(_, central)| central.as_ref()?.here.as_ref());
    here.is_some_and(|here| here.on)
}

/// The server `key` is there, so what it says holds from now on.
pub(super) fn joined(cx: &AppContext, key: Key) {
    if server(cx).as_ref() == Some(&key) {
        cx.central().unread.set(true);
    }
    settle(cx);
    look(cx, key);
}

/// The connection to the server `added` was made or ended, or the server was removed.
pub(crate) fn added_changed(cx: &AppContext, added: &str) {
    let key = Some(added.to_owned());
    let state = cx.central();
    let Some(client) = client(cx, &key) else {
        state.renewed.borrow_mut().remove(added);
        if cx.servers().target(added).is_none() {
            state.told.borrow_mut().remove(&key);
        }
        return settle(cx);
    };
    if client.can(CENTRAL) {
        state.renewed.borrow_mut().remove(added);
    } else if let Some(is_refused) = state.renewed.borrow_mut().get_mut(added) {
        *is_refused = true;
    }
    joined(cx, key);
}

/// Asks the server `key` what it has, and follows what that means.
pub(super) fn look(cx: &AppContext, key: Key) {
    #[cfg(feature = "selftest")]
    if super::selftest_probe::has_servers(cx) {
        return followed(cx, &key);
    }
    let Some(client) = client(cx, &key) else { return };
    let state = cx.central();
    if !client.can(SERVERS) {
        // One that knows no others keeps what it has.
        if key.is_none() {
            state.told.borrow_mut().insert(key.clone(), Told::default());
        }
        return followed(cx, &key);
    }
    let turn = state.look.get() + 1;
    state.look.set(turn);
    state.looks.borrow_mut().insert(key.clone(), turn);
    crate::linked_servers::look(cx, key.clone(), move |cx, told| {
        let state = cx.central();
        if state.looks.borrow().get(&key) != Some(&turn) {
            return;
        }
        match told {
            Ok(told) => {
                if let Some(key) = &key {
                    crate::servers::know(cx, key, &told.0.server);
                }
                state.told.borrow_mut().insert(key.clone(), told);
            }
            Err(why) => {
                ide_core::diag::report("looking for the central workspace", why.0);
                if key.is_none() {
                    state.told.borrow_mut().entry(None).or_default();
                }
            }
        }
        followed(cx, &key);
    });
}

/// Follows what the server `key` told, and reads what it has where it is the one to ask.
fn followed(cx: &AppContext, key: &Key) {
    settle(cx);
    let state = cx.central();
    if server(cx).as_ref() != Some(key) {
        return;
    }
    if state.unread.take() {
        super::read_anew(cx);
    } else if state.doubts.get() {
        super::read(cx);
    }
}

fn places(cx: &AppContext) -> Vec<Place> {
    #[cfg(feature = "selftest")]
    if let Some(places) = super::selftest_probe::places(cx) {
        return places;
    }
    let told = cx.central().told.borrow();
    let place = |(key, name): (Key, String)| {
        let known = told.get(&key).cloned();
        let (servers, central) = known.map_or_else(
            || (Err(Untold::Because(String::new())), None),
            |(servers, central)| (Ok(servers), central),
        );
        Place {
            key,
            name,
            told: servers,
            central,
        }
    };
    crate::linked_servers::names(cx).into_iter().map(place).collect()
}

fn found(cx: &AppContext) -> Whereabouts {
    let places = places(cx);
    let key_of = |id: &str| -> Option<Key> {
        let is_it = |place: &&Place| place.told.as_ref().is_ok_and(|told| told.server == id);
        let told = places.iter().find(is_it).map(|place| place.key.clone());
        told.or_else(|| cx.servers().known_as(id).map(Some))
    };
    let is_joined = |key: &Key| client(cx, key).is_some();
    find(
        &places,
        &Contacts {
            key_of: &key_of,
            is_joined: &is_joined,
        },
    )
}

/// What the views show of where it is, from now on.
pub(super) fn shown_now(cx: &AppContext) -> (Whereabouts, Option<Away>) {
    (cx.central().stands.borrow().clone(), away(cx))
}

/// Goes by what every server told last: another one is asked from now on where the central workspace went there.
pub(super) fn settle(cx: &AppContext) {
    let state = cx.central();
    let (before, had_row) = (server(cx), state.pinned().is_some());
    let now = found(cx);
    let key = now.key().cloned();
    let is_other = key.is_some() && key != before;
    // A move ends where it began or elsewhere, and what was read stays until then.
    let has_moved = is_other && state.last.replace(key.clone()) != key;
    state.stands.replace(now);
    if has_moved {
        state.switches.set(had_row);
        state.overview.replace(None);
        state.talk.replace(None);
        state.quiet.set(None);
    }
    if let Some(Some(added)) = &key {
        offer(cx, added);
    }
    if !is_offered(cx) {
        state.away.set(true);
    }
    if is_other {
        state.unread.set(!is_offered(cx));
        if is_offered(cx) {
            super::read_anew(cx);
        }
    }
    // The connection ended or began before this, so only what the views were told says what they show.
    if has_moved || *state.shown.borrow() != shown_now(cx) {
        super::changed(cx);
    }
    if key.is_none() {
        again_soon(cx);
    }
}

/// Connects the server `key` anew, once, where it came before it had the central workspace and so does not offer it.
fn offer(cx: &AppContext, key: &str) {
    let came_before = cx.servers().client(key).is_some_and(|client| !client.can(CENTRAL));
    if came_before && !cx.central().renewed.borrow().contains_key(key) {
        cx.central().renewed.borrow_mut().insert(key.to_owned(), false);
        crate::servers::renew(cx, key);
    }
}

/// Looks at every server again after a while, as nobody tells the app how a move between others goes on.
fn again_soon(cx: &AppContext) {
    if cx.central().asks_again.replace(true) {
        return;
    }
    let back = cx.back();
    ide_core::main_thread::main_after(AGAIN, move || {
        back.with(|cx: &Rc<AppContext>| {
            cx.central().asks_again.set(false);
            if server(cx).is_none() {
                for (key, _) in crate::linked_servers::names(cx) {
                    look(cx, key);
                }
                again_soon(cx);
            }
        });
    });
}
