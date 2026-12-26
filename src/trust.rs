//! Whether the user trusts a folder (E22), as the main thread asks it: the disk answers on a lane of its own, and the
//! main thread waits for it only so long, since a network volume that hangs answers never (E513). Until the answer is
//! there the folder counts as not trusted; a late yes tells the parts of the windows that wait for trust.
//!
//! No answer is kept for what starts programs: a link on the way to a folder can lead elsewhere the next moment, and
//! what it leads to then must not inherit the trust.

use std::path::Path;
use std::rc::Rc;

use ide_core::lane::{Answer, Lane};
use ide_core::main_thread::marker;
use ide_project::TrustStore;
use ide_window_model::trust::{Next, WAIT};
use objc2::MainThreadMarker;

use crate::context::{AppContext, Back};
use crate::util::main_soon;

/// The windows of an app context, whose parts wait for the user's trust in their folders.
pub(crate) trait HearsTrust: Sized + 'static {
    fn trust_changed(cx: &Rc<AppContext<Self>>, folder: &Path);
}

/// The threads that ask whether a folder is trusted: one on a volume that hangs holds its thread for good.
static TRUST: Lane = Lane::with_start("ide-trust", 8, 64, ide_core::priority::user_initiated);

/// Whether the user trusts `folder` or a folder above it; not while the disk has not said so.
pub(crate) fn is_trusted<W: HearsTrust>(cx: &AppContext<W>, folder: &Path) -> bool {
    let questions = cx.trust();
    let wait = match questions.next(folder) {
        Next::Known(trusted) => return trusted,
        Next::Ask(wait) => wait,
    };
    let asked = folder.to_path_buf();
    match TRUST.ask_within(wait, move || is_trusted_on_disk(&asked)) {
        Ok(Answer::Now(trusted)) => {
            let trusted = trusted.unwrap_or(false);
            questions.in_time(folder, trusted);
            trusted
        }
        Ok(Answer::Later(pending)) => {
            questions.late(folder);
            let (back, folder) = (cx.back(), folder.to_path_buf());
            pending.then(move |trusted| {
                main_soon(move || {
                    back.with(|cx| came(cx, &folder, trusted.unwrap_or(false)));
                });
            });
            false
        }
        Err(refused) => {
            crate::diag::report("asking whether a folder is trusted", format!("{refused:?}"));
            false
        }
    }
}

/// [`is_trusted`] for what only shows it: the disk's last answer, checked in the background so that the next look shows
/// what changed; the first look waits as [`is_trusted`] does. Nothing may start a program by it.
pub(crate) fn shows_trusted<W: HearsTrust>(cx: &AppContext<W>, folder: &Path) -> bool {
    let questions = cx.trust();
    let Some(shown) = questions.shown(folder) else {
        return is_trusted(cx, folder);
    };
    if let Some(check) = questions.check(folder) {
        let (back, asked) = (cx.back(), folder.to_path_buf());
        let answered = asked.clone();
        let sent = TRUST.ask(
            move || is_trusted_on_disk(&asked),
            move |trusted| {
                main_soon(move || {
                    back.with(|cx| cx.trust().checked(&answered, check, trusted));
                });
            },
        );
        if sent.is_err() {
            questions.checked(folder, check, None);
        }
    }
    shown
}

fn came<W: HearsTrust>(cx: &Rc<AppContext<W>>, folder: &Path, trusted: bool) {
    if cx.trust().came(folder, trusted) {
        cx.trust().telling(folder, || W::trust_changed(cx, folder));
    }
}

/// As [`is_trusted`] for what may ask from any thread; a worker waits for the disk itself.
pub(crate) fn is_trusted_from<W: HearsTrust>(back: &Back<W>, folder: &Path) -> bool {
    if MainThreadMarker::new().is_some() {
        return back.with(|cx| is_trusted(cx, folder)).unwrap_or(false);
    }
    is_trusted_on_disk(folder)
}

/// Whether the app refuses to trust `folder` at all, as one too broad to be a project; also while the disk does not say.
pub(crate) fn refuses(folder: &Path) -> bool {
    let asked = folder.to_path_buf();
    match TRUST.ask_within(WAIT, move || too_broad(&asked)) {
        Ok(Answer::Now(refused)) => refused.unwrap_or(true),
        Ok(Answer::Later(_)) | Err(_) => true,
    }
}

/// Trusts `folder` and everything below it, then runs `then` with the app context on the main thread.
pub(crate) fn grant<W: 'static>(cx: &AppContext<W>, folder: &Path, then: impl FnOnce(&Rc<AppContext<W>>) + 'static) {
    let Some(mtm) = marker() else { return };
    let (back, folder) = (cx.back(), folder.to_path_buf());
    let granted = folder.clone();
    ide_ui_common::disk::asked_here(
        mtm,
        &TRUST,
        "trusting a folder",
        move || trust(&folder),
        move |()| {
            back.with(|cx| {
                cx.trust().granted(&granted);
                then(cx);
            });
        },
    );
}

/// Whether the user trusts `folder` or a folder above it, asking the disk; the main thread asks [`is_trusted`].
pub(crate) fn is_trusted_on_disk(folder: &Path) -> bool {
    ide_core::main_guard::blocking("whether a folder is trusted");
    TrustStore::open().is_trusted(folder)
}

/// Whether `folder` holds too much to be trusted as a whole, like the home folder or Downloads, asking the disk.
pub(crate) fn too_broad(folder: &Path) -> bool {
    ide_core::main_guard::blocking("whether a folder is too broad to trust");
    TrustStore::open().refuses(folder)
}

pub(crate) fn trust(folder: &Path) {
    if let Err(error) = TrustStore::open().trust(folder) {
        crate::diag::report("trusting a folder", error);
    }
}
