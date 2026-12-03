//! Copies of unsaved text against a crash (E24): written on a lane of their own once typing rests, and a few seconds into
//! steady typing at the latest, and removed once the text is saved or given up. The app says where they go and how they
//! are sealed; without an answer no copy is written, and while the key has not come the copies wait for it.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ide_core::lane::Lane;
use ide_document::recovery::{Debounce, Recovery, RecoveryId};
use objc2::DefinedClass;

use super::view::EditorTextView;
use crate::State;
use crate::host::NoCopies;
use crate::util::main_after;

/// Writes the copies into the app's own data folder, apart from the disk lane, where a volume that stopped answering
/// may hold up every job behind it for minutes.
static COPIES: Lane = Lane::with_start("ide-recovery", 1, 64, ide_core::priority::background);

/// How long typing rests before a copy is written.
const QUIET: Duration = Duration::from_secs(2);
/// How long steady typing goes on before a copy is written all the same.
const LONGEST: Duration = Duration::from_secs(10);

/// The copies of unsaved text that are due and when the timer that writes them fires.
pub(crate) struct RecoveryCopies {
    due: RefCell<Debounce>,
    /// When the timer that writes the copies due fires, if one is set.
    timer: Cell<Option<Instant>>,
    /// Where the copies go once the host said so, `None` once it had no answer for the session.
    place: OnceCell<Option<Recovery>>,
    /// Whether a copy waiting for the key was reported.
    waiting_told: Cell<bool>,
}

/// Why no copy can be written now.
#[derive(Debug, PartialEq, Eq)]
enum Unsealed {
    /// The key has not come yet.
    Waiting,
    /// There is none for the session.
    Never,
}

/// Where the copies go and how they are sealed; `None` while the key has not come, and for the session once there is
/// none.
pub(crate) fn place(cx: &State) -> Option<Recovery> {
    sealing(&cx.editor().recovery_copies).ok()
}

fn sealing(copies: &RecoveryCopies) -> Result<Recovery, Unsealed> {
    settle(&copies.place, || crate::host::host().copies())
}

/// What `place` knows, asking `ask` while it knows nothing; every answer but `Waiting` stays for the session, so a
/// keychain that refused is not asked on every save again.
fn settle(
    place: &OnceCell<Option<Recovery>>,
    ask: impl FnOnce() -> Result<Recovery, NoCopies>,
) -> Result<Recovery, Unsealed> {
    if let Some(known) = place.get() {
        return known.clone().ok_or(Unsealed::Never);
    }
    match ask() {
        Ok(found) => {
            let _ = place.set(Some(found.clone()));
            Ok(found)
        }
        Err(NoCopies::Waiting) => Err(Unsealed::Waiting),
        Err(NoCopies::Never(why)) => {
            ide_core::diag::report(
                "the place of the editors' copies",
                format!("{why}; no copies this session"),
            );
            let _ = place.set(None);
            Err(Unsealed::Never)
        }
    }
}

impl Default for RecoveryCopies {
    fn default() -> Self {
        RecoveryCopies {
            due: RefCell::new(Debounce::new(QUIET, LONGEST)),
            timer: Cell::new(None),
            place: OnceCell::new(),
            waiting_told: Cell::new(false),
        }
    }
}

/// The text of `view`, an editor of `cx`, changed; its copy is written once the change is due.
pub(crate) fn changed(cx: &State, view: &EditorTextView) {
    let now = Instant::now();
    let copies = &cx.editor().recovery_copies;
    copies.due.borrow_mut().changed(&view.ivars().file.recovery, now);
    arm(copies);
}

fn arm(copies: &RecoveryCopies) {
    let Some(next) = copies.due.borrow().next_due() else {
        return;
    };
    if copies.timer.get().is_some_and(|set| set <= next) {
        return;
    }
    copies.timer.set(Some(next));
    main_after(next.saturating_duration_since(Instant::now()), fire);
}

fn fire() {
    let cx = crate::state();
    let copies = &cx.editor().recovery_copies;
    copies.timer.set(None);
    let due = copies.due.borrow_mut().due(Instant::now());
    if !due.is_empty() {
        for view in cx.editors().live() {
            if due.contains(&view.ivars().file.recovery) {
                store(&cx, &view);
            }
        }
    }
    arm(copies);
}

/// Writes a copy of the text of `view`, an editor of `cx`, if it has unsaved changes, else drops the copy; the writing
/// happens on the copies' lane, in the order asked for.
pub(crate) fn store(cx: &State, view: &EditorTextView) {
    let id = view.ivars().file.recovery.clone();
    let document = view.document();
    if !document.is_dirty() {
        drop(document);
        drop_copy(&cx.editor().recovery_copies, id);
        return;
    }
    let copies = &cx.editor().recovery_copies;
    let place = match sealing(copies) {
        Ok(place) => place,
        Err(Unsealed::Waiting) => {
            drop(document);
            if !copies.waiting_told.replace(true) {
                ide_core::diag::report("recovery copy", "waiting for the key");
            }
            copies.due.borrow_mut().changed(&id, Instant::now());
            arm(copies);
            return;
        }
        Err(Unsealed::Never) => return,
    };
    let snapshot = document.snapshot();
    let title = document.path().map(|path| path.display().to_string());
    drop(document);
    let project = view.workspace().and_then(|workspace| workspace.project());
    let job = {
        let id = id.clone();
        move || {
            let stored = place.store(&id, &snapshot, title.as_deref(), project.as_deref());
            if let Err(error) = stored {
                ide_core::diag::report("recovery copy", error);
            }
        }
    };
    if COPIES.try_run(job).is_err() {
        copies.due.borrow_mut().changed(&id, Instant::now());
        arm(copies);
    }
}

/// Drops the copy of `view`, an editor of `cx` that was saved or closed.
pub(crate) fn discard(cx: &State, view: &EditorTextView) {
    drop_copy(&cx.editor().recovery_copies, view.ivars().file.recovery.clone());
}

fn drop_copy(copies: &RecoveryCopies, id: RecoveryId) {
    copies.due.borrow_mut().forget(&id);
    let Ok(place) = sealing(copies) else { return };
    let job = {
        let (id, place) = (id.clone(), place.clone());
        move || {
            if let Err(error) = place.discard(&id) {
                ide_core::diag::report("recovery copy", error);
            }
        }
    };
    if COPIES.try_run(job).is_err()
        && let Err(error) = place.discard(&id)
    {
        ide_core::diag::report("recovery copy", error);
    }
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
        drop_copy(&cx.editor().recovery_copies, id.clone());
    }
    let (done, finished) = mpsc::channel();
    let queued = COPIES.try_run(move || {
        let _ = done.send(());
    });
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ide_document::recovery::Sealer;

    use super::*;

    struct Plain;

    impl Sealer for Plain {
        fn seal(&self, plain: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(plain.to_vec())
        }

        fn open(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(sealed.to_vec())
        }
    }

    /// A keychain that refused the key, as when the user denied access, is asked once a session, not on every copy,
    /// save and close; one that has not answered yet is asked again.
    #[test]
    fn only_a_key_still_to_come_is_asked_for_again() {
        let asked = Cell::new(0);
        let place = OnceCell::new();
        let waiting = || {
            asked.set(asked.get() + 1);
            Err(NoCopies::Waiting)
        };
        assert_eq!(settle(&place, waiting).err(), Some(Unsealed::Waiting));
        assert_eq!(settle(&place, waiting).err(), Some(Unsealed::Waiting));
        assert_eq!(asked.get(), 2);
        let refused = || {
            asked.set(asked.get() + 1);
            Err(NoCopies::Never(String::from("denied")))
        };
        for _ in 0..3 {
            assert_eq!(settle(&place, refused).err(), Some(Unsealed::Never));
        }
        assert_eq!(asked.get(), 3, "the refusal stays");
        let place = OnceCell::new();
        let found = || {
            let dir = std::env::temp_dir().join("ide-ui-editor-sealing");
            Ok(Recovery::sealed(dir, Arc::new(Plain)))
        };
        assert!(settle(&place, found).is_ok());
        assert!(settle(&place, || -> Result<Recovery, NoCopies> { unreachable!("asked again") }).is_ok());
    }
}
