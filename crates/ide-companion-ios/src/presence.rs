//! The app in front: rounds of telling the Macs so, and which threads this iPhone shows.

use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::MainThreadMarker;
use objc2_ui_kit::{UIApplication, UIApplicationState};

use crate::clock::local;
use crate::context::{launched_with, sender, with_cloud, with_context};
use crate::link;
use crate::watched_threads::{Presence, Watching};

/// Starts a new round of presence as the app came to the front; its number.
pub(crate) fn front(mtm: MainThreadMarker) -> u64 {
    let round = next_round(mtm);
    with_context(mtm, |c| {
        c.watching.borrow_mut().front();
        Some(())
    });
    present(mtm, round);
    round
}

/// Whether round `round` of presence still lasts.
pub(crate) fn is_current(mtm: MainThreadMarker, round: u64) -> bool {
    with_context(mtm, |c| Some(c.rounds.get() == round)).unwrap_or(false)
}

/// Starts a new round of presence, ending the one before; its number.
pub(crate) fn next_round(mtm: MainThreadMarker) -> u64 {
    with_context(mtm, |c| {
        let round = c.rounds.get() + 1;
        c.rounds.set(round);
        Some(round)
    })
    .unwrap_or_default()
}

/// Notes that the thread of session `session` came on screen, or left it when not `on`, and tells the Macs at once
/// when that changes the sessions watched.
pub(crate) fn shown(mtm: MainThreadMarker, session: &str, on: bool) {
    with_context(mtm, |c| {
        c.watching.borrow_mut().shown(session, on);
        Some(())
    });
    let active = UIApplication::sharedApplication(mtm).applicationState() == UIApplicationState::Active;
    if active && !launched_with("-demo") {
        write_presence(mtm, Watching::changed);
    }
}

/// Whether the Macs were told that this iPhone watches session `session`.
pub(crate) fn watches(mtm: MainThreadMarker, session: &str) -> bool {
    with_context(mtm, |c| Some(c.watching.borrow().watches(session))).unwrap_or(false)
}

/// Has the Macs write the thread of session `session` while `on`, for what reads it without its screen.
pub(crate) fn asked(mtm: MainThreadMarker, session: &str, on: bool) {
    with_context(mtm, |c| {
        c.watching.borrow_mut().asked(session, on);
        Some(())
    });
    write_presence(mtm, Watching::changed);
}

/// Tells the Macs the app is in front, again every minute and every ten seconds while it shows a thread, as long as
/// round `round` lasts.
fn present(mtm: MainThreadMarker, round: u64) {
    if !is_current(mtm, round) {
        return;
    }
    write_presence(mtm, Watching::tick);
    let every = Duration::from_secs_f64(ide_companion::WATCH_EVERY_MS / 1000.0);
    let when = DispatchTime::try_from(every).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            present(mtm, round);
        }
    });
}

/// Writes the presence record if `due` says what it is to say at the time given, as Macs that take `Watch` or not.
fn write_presence(mtm: MainThreadMarker, due: fn(&mut Watching, f64, bool) -> Option<Presence>) {
    let from = sender(mtm);
    let Some(device) = from.device.clone() else { return };
    let watch = from.abilities.watch();
    let Some(presence) = with_context(mtm, |c| due(&mut c.watching.borrow_mut(), local(), watch)) else {
        return;
    };
    with_cloud(mtm, |cloud| match presence {
        Presence::Here => link::here(cloud, &device),
        Presence::Watch(sessions) => link::watch(cloud, from, sessions),
    });
}
