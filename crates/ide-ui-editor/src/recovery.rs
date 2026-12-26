//! Copies of unsaved text against a crash (E24): written on a lane of their own once typing rests, and a few seconds into
//! steady typing at the latest, and removed once the text is saved or given up. The app says where they go and how they
//! are sealed; without an answer no copy is written, and while the key has not come the copies wait for it.

use std::cell::OnceCell;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ide_core::lane::Refused;
use ide_document::recovery::{Recovery, RecoveryId};
use objc2::DefinedClass;

use crate::followers::Turn;
use crate::held::order::{Act, Content};
use crate::held::recovery::RecoveryCopies;
use crate::host::NoCopies;
use crate::util::main_after;
use crate::view::{EditorTextView, Follower, State};

#[cfg(test)]
mod tests;

/// How long a removal the copies' lane refused waits before it asks again.
const RETRY: Duration = Duration::from_millis(500);

/// Whether copies can be written now.
enum Sealing {
    /// They go there.
    At(Recovery),
    /// The key has not come yet.
    Waiting,
    /// There is none for the session, for the reason in the log.
    Never,
}

/// Where the copies go and how they are sealed; `None` while the key has not come, and for the session once there is
/// none.
pub(crate) fn place(cx: &State) -> Option<Recovery> {
    match sealing(cx.copies()) {
        Sealing::At(place) => Some(place),
        Sealing::Waiting | Sealing::Never => None,
    }
}

fn sealing(copies: &RecoveryCopies) -> Sealing {
    settle(&copies.place, || crate::host::copies_host().copies())
}

/// What `place` knows, asking `ask` while it knows nothing; every answer but `Waiting` stays for the session, so a
/// keychain that refused is not asked on every save again.
fn settle(place: &OnceCell<Option<Recovery>>, ask: impl FnOnce() -> Result<Recovery, NoCopies>) -> Sealing {
    if let Some(known) = place.get() {
        return known.clone().map_or(Sealing::Never, Sealing::At);
    }
    match ask() {
        Ok(found) => {
            let _ = place.set(Some(found.clone()));
            Sealing::At(found)
        }
        Err(NoCopies::Waiting) => Sealing::Waiting,
        Err(NoCopies::Never(why)) => {
            ide_core::diag::report(
                "the place of the editors' copies",
                format!("{why}; no copies this session"),
            );
            let _ = place.set(None);
            Sealing::Never
        }
    }
}

/// The copy of unsaved text against a crash is written once typing rests.
pub(crate) const CRASH_COPY: Follower = Follower::once(
    ide_core::signpost::name!("edit: recovery"),
    Turn::Schedule,
    |view: &EditorTextView, _| changed(view.cx(), view),
)
.restarting(|view: &EditorTextView| changed(view.cx(), view));

/// The text of `view`, an editor of `cx`, changed; its copy is written once the change is due.
pub(crate) fn changed(cx: &State, view: &EditorTextView) {
    let now = Instant::now();
    cx.copies().due.borrow_mut().changed(&view.ivars().file.recovery, now);
    arm(cx);
}

/// A save of `view`, an editor of `cx`, ended: its copy goes once the text is saved, and otherwise the text typed
/// meanwhile is copied anew with the text just written as its base.
pub(crate) fn saved(cx: &State, view: &EditorTextView) {
    let dirty = view.document().is_dirty();
    after_save(cx, &view.ivars().file.recovery, dirty);
}

fn after_save(cx: &State, id: &RecoveryId, dirty: bool) {
    if dirty {
        cx.copies().due.borrow_mut().changed(id, Instant::now());
        arm(cx);
    } else {
        drop_copy(cx, id.clone());
    }
}

fn arm(cx: &State) {
    let copies = cx.copies();
    let retry = (!copies.removals.borrow().is_empty()).then(|| Instant::now() + RETRY);
    let Some(next) = copies.due.borrow().next_due().into_iter().chain(retry).min() else {
        return;
    };
    if copies.timer.get().is_some_and(|set| set <= next) {
        return;
    }
    copies.timer.set(Some(next));
    let way = cx.way();
    main_after(next.saturating_duration_since(Instant::now()), move || {
        way.with(fire);
    });
}

fn fire(cx: &State) {
    let copies = cx.copies();
    copies.timer.set(None);
    let removals = std::mem::take(&mut *copies.removals.borrow_mut());
    for id in removals {
        drop_copy(cx, id);
    }
    let due = copies.due.borrow_mut().due(Instant::now());
    if !due.is_empty() {
        for view in cx.editors().live() {
            if due.contains(&view.ivars().file.recovery) {
                store(cx, &view);
            }
        }
    }
    arm(cx);
}

/// Writes a copy of the text of `view`, an editor of `cx`, if it has unsaved changes, else drops the copy; the writing
/// happens on the copies' lane, in the order asked for.
pub(crate) fn store(cx: &State, view: &EditorTextView) {
    let id = view.ivars().file.recovery.clone();
    let document = view.document();
    if !document.is_dirty() {
        drop(document);
        drop_copy(cx, id);
        return;
    }
    let Some(place) = place_or_wait(cx, &id) else {
        return;
    };
    let snapshot = document.snapshot();
    let title = document.path().map(|path| path.display().to_string());
    drop(document);
    let project = view.workspace().and_then(|workspace| workspace.project());
    let content = Content {
        snapshot,
        title,
        project,
    };
    write_copy(cx, place, id, content);
}

/// Where the copies go; `None` without a place, then waiting for the key with the copy `id` due again.
fn place_or_wait(cx: &State, id: &RecoveryId) -> Option<Recovery> {
    let copies = cx.copies();
    match sealing(copies) {
        Sealing::At(place) => Some(place),
        Sealing::Waiting => {
            if !copies.waiting_told.replace(true) {
                ide_core::diag::report("recovery copy", "waiting for the key");
            }
            copies.due.borrow_mut().changed(id, Instant::now());
            arm(cx);
            None
        }
        Sealing::Never => None,
    }
}

fn write_copy(cx: &State, place: Recovery, id: RecoveryId, content: Content) {
    let copies = cx.copies();
    copies.removals.borrow_mut().remove(&id);
    if let Err(Refused::Full | Refused::Stopped) = submit(copies, place, id.clone(), Act::Store(content)) {
        copies.due.borrow_mut().changed(&id, Instant::now());
        arm(cx);
    }
}

/// Drops the copy of `view`, an editor of `cx` that was saved or closed.
pub(crate) fn discard(cx: &State, view: &EditorTextView) {
    drop_copy(cx, view.ivars().file.recovery.clone());
}

fn drop_copy(cx: &State, id: RecoveryId) {
    let copies = cx.copies();
    copies.due.borrow_mut().forget(&id);
    let Some(place) = place(cx) else { return };
    if let Err(Refused::Full | Refused::Stopped) = submit(copies, place, id.clone(), Act::Discard) {
        copies.removals.borrow_mut().insert(id);
        arm(cx);
    }
}

/// Queues `act` for the copy `id` on the lane, in a turn that every earlier request of the copy gives way to.
fn submit(copies: &RecoveryCopies, place: Recovery, id: RecoveryId, act: Act) -> Result<(), Refused> {
    let turn = copies.order.claim(&id);
    let order = Arc::clone(&copies.order);
    (copies.lane)(Box::new(move || {
        if let Err(error) = order.run(&place, &id, turn, &act) {
            ide_core::diag::report("recovery copy", error);
        }
    }))
}

/// What a quit waits for of the copies: the copies' lane to have written and removed what it was asked to.
pub struct QuitCopies {
    ids: Vec<RecoveryId>,
    place: Option<Recovery>,
    finished: Option<mpsc::Receiver<()>>,
}

/// At a quit the user agreed to: drops the copies of every open editor, whose text is saved or given up; what to wait
/// for before the app ends.
pub(crate) fn quit(cx: &State) -> QuitCopies {
    let ids: Vec<RecoveryId> = cx
        .editors()
        .live()
        .iter()
        .map(|view| view.ivars().file.recovery.clone())
        .collect();
    for id in &ids {
        drop_copy(cx, id.clone());
    }
    let (done, finished) = mpsc::channel();
    let queued = (cx.copies().lane)(Box::new(move || {
        let _ = done.send(());
    }));
    QuitCopies {
        ids,
        place: place(cx),
        finished: queued.is_ok().then_some(finished),
    }
}

impl QuitCopies {
    /// Waits up to `limit` for the lane, on any thread; removals it has not reached by then are done here instead,
    /// since a copy left behind would come back at the next launch.
    pub fn finish(self, limit: Duration) {
        if self
            .finished
            .is_some_and(|finished| finished.recv_timeout(limit).is_ok())
        {
            return;
        }
        ide_core::diag::report("recovery copy", "the lane did not finish before the quit");
        let Some(place) = &self.place else { return };
        for id in &self.ids {
            if let Err(error) = place.discard(id) {
                ide_core::diag::report("recovery copy", error);
            }
        }
    }
}
