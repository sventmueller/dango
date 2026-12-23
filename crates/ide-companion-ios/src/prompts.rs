//! The prompts in the outbox on the iPhone: held on the main thread, read and written on a serial queue of its own
//! (E421) with the device's protection; a prompt counts as on its way once its write landed (E413).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;

use crate::context::with_outbox;
use crate::outbox::{Added, Entry, Landing, Note, Outbox, Store, Unkept, images_folder, path};

/// How old an image no prompt needs must be before the launch removes it, so one just attached stays.
const ORPHAN_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// The time the outbox counts in, in milliseconds since 1970: iCloud's, which commands are sent at (E422).
pub(crate) fn now() -> f64 {
    crate::clock::now()
}

/// Hands the outbox's content to the queue, the first time with the prompt `added`.
fn persist(store: &Store, added: Option<Added>) {
    let Some(bytes) = store.outbox.borrow().as_ref().map(Outbox::encode) else {
        return;
    };
    let write = store.writes.borrow_mut().begin(added);
    store.queue().exec_async(move || {
        let landed = write_file(&bytes);
        DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                written(mtm, write, landed);
            }
        });
    });
}

/// Writes `bytes` as the outbox's file; whether it landed.
fn write_file(bytes: &[u8]) -> bool {
    let Some(path) = path() else { return false };
    match ide_companion::outbox::write_atomic(&path, bytes) {
        Ok(()) => {
            if !bytes.is_empty() {
                crate::protected::protect(&path);
            }
            true
        }
        Err(why) => {
            eprintln!("companion: the outbox was not written: {why}");
            false
        }
    }
}

/// Write `write` ended: tells the prompts that wait for it, after taking back all that did not land at once, so no
/// write brings one of them after its sender heard it was not kept.
fn written(mtm: MainThreadMarker, write: u64, landed: bool) {
    let (added, kept) = match with_outbox(mtm, |store| store.writes.borrow_mut().ended(write, landed)) {
        Some(Landing::Kept(added)) => (added, Ok(())),
        Some(Landing::Lost(added)) => (added, Err(Unkept::Unwritten)),
        Some(Landing::Open) | None => return,
    };
    if added.is_empty() {
        return;
    }
    with_outbox(mtm, |store| {
        let mut unconfirmed = store.unconfirmed.borrow_mut();
        for added in &added {
            unconfirmed.remove(&added.id);
        }
    });
    let mut told = Vec::new();
    change(mtm, |outbox| {
        for Added { id, replaced, done } in added {
            crate::diag::note(&id, if kept.is_ok() { "kept" } else { "not kept" });
            if kept.is_err() {
                outbox.unswap(&id, replaced);
            }
            told.push(done);
        }
        kept.is_err()
    });
    for done in told {
        done(mtm, kept);
    }
}

/// Runs `then` once the outbox's file was read, at once where it was; it is read on the queue the first time.
pub(crate) fn then(mtm: MainThreadMarker, then: impl FnOnce(MainThreadMarker, bool) + 'static) {
    let mut then = Some(then);
    let ready = with_outbox(mtm, |store| {
        if store.outbox.borrow().is_some() {
            return true;
        }
        if let Some(then) = then.take() {
            store.waiting.borrow_mut().push(Box::new(then));
        }
        if !store.loading.replace(true) {
            let at = now();
            store.queue().exec_async(move || {
                let read = path().map(|path| Outbox::load(&path, at));
                DispatchQueue::main().exec_async(move || {
                    if let Some(mtm) = MainThreadMarker::new() {
                        loaded(mtm, read);
                    }
                });
            });
        }
        false
    });
    if let Some(then) = then {
        then(mtm, ready == Some(true));
    }
}

fn loaded(mtm: MainThreadMarker, read: Option<std::io::Result<Outbox>>) {
    let Some(waiting) = with_outbox(mtm, |store| {
        store.loading.set(false);
        match read {
            Some(Ok(outbox)) => *store.outbox.borrow_mut() = Some(outbox),
            Some(Err(why)) => eprintln!("companion: the outbox cannot be read: {why}"),
            None => {}
        }
        let ready = store.outbox.borrow().is_some();
        (std::mem::take(&mut *store.waiting.borrow_mut()), ready)
    }) else {
        return;
    };
    let (waiting, ready) = waiting;
    for then in waiting {
        then(mtm, ready);
    }
}

/// Changes the outbox with `change`, which says whether it changed anything, and writes it then; `None` while the
/// file has not been read.
fn change(mtm: MainThreadMarker, change: impl FnOnce(&mut Outbox) -> bool) -> Option<bool> {
    with_outbox(mtm, |store| {
        let changed = change(store.outbox.borrow_mut().as_mut()?);
        if changed {
            persist(store, None);
        }
        Some(changed)
    })
    .flatten()
}

fn read<T>(mtm: MainThreadMarker, f: impl FnOnce(&Outbox) -> T) -> Option<T> {
    with_outbox(mtm, |store| store.outbox.borrow().as_ref().map(f)).flatten()
}

/// Keeps `entry` until its receipt, in place of the prompt of command `old`, if any, in one write, so a crash leaves one
/// of them (C19); `done` hears once the write landed, from when the prompt is on its way (E413). Where it does not land,
/// `old` waits again as before.
pub(crate) fn keep_instead(
    mtm: MainThreadMarker,
    old: Option<String>,
    entry: Entry,
    done: impl FnOnce(MainThreadMarker, Result<(), Unkept>) + 'static,
) {
    then(mtm, move |mtm, _| {
        let id = entry.command.id.clone();
        let added = with_outbox(mtm, |store| match store.outbox.borrow_mut().as_mut() {
            Some(outbox) => outbox.swap(old.as_deref(), entry).map_err(Unkept::from),
            None => Err(Unkept::Unreadable),
        });
        let replaced = match added {
            Some(Ok(replaced)) => replaced,
            failed => {
                crate::diag::note(&id, "not kept");
                return done(mtm, Err(failed.and_then(Result::err).unwrap_or(Unkept::Unreadable)));
            }
        };
        let added = Added {
            id: id.clone(),
            replaced,
            done: Box::new(done),
        };
        with_outbox(mtm, |store| {
            store.unconfirmed.borrow_mut().insert(id);
            persist(store, Some(added));
        });
    });
}

/// Points the prompts to the sessions their server tabs have in `sessions` now, and closes with `why` those whose tab
/// a server with a prefix among `answering` no longer lists: whether that changed anything, and the commands closed.
pub(crate) fn readdress(
    mtm: MainThreadMarker,
    sessions: &[ide_companion::Session],
    answering: &HashSet<String>,
    why: &str,
) -> (bool, Vec<String>) {
    let mut closed = Vec::new();
    let changed = change(mtm, |outbox| {
        let readdressed = outbox.readdress(sessions);
        closed = outbox.close_gone(sessions, answering, why);
        readdressed || !closed.is_empty()
    });
    (changed == Some(true), closed)
}

/// Sends the prompts to thread `old` to `new`, the id its server gives it now.
pub(crate) fn rebind(mtm: MainThreadMarker, old: &str, new: &str) {
    change(mtm, |outbox| outbox.rebind(old, new));
}

/// Notes that rows showed the prompts `ids` as no longer going, from when they may be dropped after a while (C18).
pub(crate) fn seen(mtm: MainThreadMarker, ids: &[String]) {
    if !ids.is_empty() {
        change(mtm, |outbox| outbox.seen(ids));
    }
}

/// Drops the prompts of the commands `ids`: the Mac has them, their lines arrived, or they go again otherwise.
pub(crate) fn settle(ids: &[String]) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if ids.is_empty() {
        return;
    }
    let ids = ids.to_vec();
    then(mtm, move |mtm, _| {
        if change(mtm, |outbox| outbox.remove(&ids)) == Some(true) {
            for id in &ids {
                crate::diag::note(id, "settled");
            }
        }
    });
}

/// Notes what the Mac said of command `id`.
pub(crate) fn note(mtm: MainThreadMarker, id: &str, note: Note) {
    let id = id.to_owned();
    then(mtm, move |mtm, _| {
        change(mtm, |outbox| outbox.note(&id, note));
    });
}

/// The user asked to send prompt `id` again under its id: it is due again, also after its unclear answers (E412).
pub(crate) fn again(mtm: MainThreadMarker, id: &str) {
    let id = id.to_owned();
    then(mtm, move |mtm, _| {
        change(mtm, |outbox| outbox.again(&id));
    });
}

/// The prompt of command `id`, while it waits; `None` too while the file has not been read.
pub(crate) fn get(mtm: MainThreadMarker, id: &str) -> Option<Entry> {
    read(mtm, |outbox| outbox.get(id).cloned()).flatten()
}

/// The prompts to thread `session`, or to its server `tab`, that wait, also those that can no longer go.
pub(crate) fn of_thread(mtm: MainThreadMarker, session: &str, tab: Option<&str>) -> Vec<Entry> {
    read(mtm, |outbox| outbox.of_thread(session, tab)).unwrap_or_default()
}

/// The new threads with a first prompt to `workspace` that wait, also those that can no longer go, and the prompts
/// to its tabs that were closed elsewhere.
pub(crate) fn of_workspace(mtm: MainThreadMarker, workspace: &str) -> Vec<Entry> {
    read(mtm, |outbox| outbox.of_workspace(workspace)).unwrap_or_default()
}

/// The prompts that go again under their ids now, by thread in order, without those whose write has not landed, and
/// before the first listing of this run without those to a server tab, whose session may have another id by now.
pub(crate) fn queues(mtm: MainThreadMarker) -> Vec<Vec<Entry>> {
    with_outbox(mtm, |store| {
        let unconfirmed = store.unconfirmed.borrow();
        let listed = store.deliveries.was_listed();
        let queues = store.outbox.borrow().as_ref().map(|outbox| outbox.queues(now()));
        (queues.unwrap_or_default().into_iter())
            .map(|queue| {
                (queue.into_iter())
                    .take_while(|entry| !unconfirmed.contains(&entry.command.id) && (listed || entry.tab.is_none()))
                    .collect::<Vec<_>>()
            })
            .filter(|queue| !queue.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

/// Removes the images of earlier runs that no prompt needs any more, off the main thread.
pub(crate) fn sweep_images(mtm: MainThreadMarker) {
    then(mtm, |mtm, ready| {
        let (Some(folder), Some(kept)) = (images_folder(), read(mtm, Outbox::images)) else {
            return;
        };
        if ready {
            crate::worker::run("companion-sweep", move || {
                ide_companion::outbox::sweep(&folder, &kept, ORPHAN_AGE)
            });
        }
    });
}

/// A new file for an image of a prompt, with the app's data (E413).
pub(crate) fn image_file(name: &str) -> Option<PathBuf> {
    let folder = images_folder()?;
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder.join(name))
}
