//! Whether the user trusts a folder (E22), as the main thread asks it: the disk answers on a lane of its own, and the
//! main thread waits for it only so long, since a network volume that hangs answers never (E513). Until the answer is
//! there the folder counts as not trusted; a late yes tells the parts of the windows that wait for trust.
//!
//! No answer is kept: a link on the way to a folder can lead elsewhere the next moment, and what it leads to then must
//! not inherit the trust.

use std::path::Path;
use std::rc::Rc;

use ide_core::lane::{Answer, Lane};
use ide_core::main_thread::marker;
use ide_window_model::trust::{Next, WAIT};

use crate::context::AppContext;
use crate::leitstand::Back;
use crate::util::main_soon;

pub(crate) use ide_window_model::trust::Questions;

/// The threads that ask whether a folder is trusted: one on a volume that hangs holds its thread for good.
static TRUST: Lane = Lane::with_start("ide-trust", 8, 64, ide_core::priority::user_initiated);

/// Whether the user trusts `folder` or a folder above it; not while the disk has not said so.
pub(crate) fn is_trusted(cx: &AppContext, folder: &Path) -> bool {
    let questions = cx.trust();
    let wait = match questions.next(folder) {
        Next::Known(trusted) => return trusted,
        Next::Ask(wait) => wait,
    };
    let asked = folder.to_path_buf();
    match TRUST.ask_within(wait, move || crate::project::is_trusted(&asked)) {
        Ok(Answer::Now(trusted)) => {
            questions.in_time(folder);
            trusted.unwrap_or(false)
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

fn came(cx: &Rc<AppContext>, folder: &Path, trusted: bool) {
    if cx.trust().came(folder, trusted) {
        cx.trust().telling(folder, || crate::window::trust_changed(cx, folder));
    }
}

/// As [`is_trusted`] for what may ask from any thread; a worker waits for the disk itself.
pub(crate) fn is_trusted_from(back: &Back, folder: &Path) -> bool {
    if marker().is_some() {
        return back.with(|cx| is_trusted(cx, folder)).unwrap_or(false);
    }
    ide_core::main_guard::blocking("whether a folder is trusted");
    crate::project::is_trusted(folder)
}

/// Whether the app refuses to trust `folder` at all, as one too broad to be a project; also while the disk does not say.
pub(crate) fn refuses(folder: &Path) -> bool {
    let asked = folder.to_path_buf();
    match TRUST.ask_within(WAIT, move || crate::project::too_broad(&asked)) {
        Ok(Answer::Now(refused)) => refused.unwrap_or(true),
        Ok(Answer::Later(_)) | Err(_) => true,
    }
}

/// Trusts `folder` and everything below it, then runs `then` with the app context on the main thread.
pub(crate) fn grant(cx: &AppContext, folder: &Path, then: impl FnOnce(&Rc<AppContext>) + 'static) {
    let Some(mtm) = marker() else { return };
    let (back, folder) = (cx.back(), folder.to_path_buf());
    let granted = folder.clone();
    ide_ui_common::disk::asked_here(
        mtm,
        &TRUST,
        "trusting a folder",
        move || crate::project::trust(&folder),
        move |()| {
            back.with(|cx| {
                cx.trust().granted(&granted);
                then(cx);
            });
        },
    );
}
