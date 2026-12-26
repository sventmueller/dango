//! Asking iCloud which account is signed in, and what this run knows of it.

use std::path::PathBuf;

use dispatch2::DispatchQueue;
use ide_cloud::Cloud;
use objc2::MainThreadMarker;
use splat_i18n::t;

use crate::context::with_outbox;
use crate::diag;
use crate::icloud_account::{Kept, Standing, Watch};

fn watch<T>(mtm: MainThreadMarker, f: impl FnOnce(&Watch) -> T) -> Option<T> {
    with_outbox(mtm, |store| f(&store.account))
}

fn standing(mtm: MainThreadMarker) -> Standing {
    // What cannot be read now counts as not known, and nothing that waited goes until iCloud names the account.
    let held = || path().and_then(|path| read(&path).ok()).is_some_and(|kept| kept.held());
    watch(mtm, |watch| watch.standing(held)).unwrap_or_default()
}

/// Whether the commands that wait must not be sent, as the iCloud account changed since they were written.
pub(crate) fn holds_back(mtm: MainThreadMarker) -> bool {
    standing(mtm) == Standing::Held
}

/// Whether the account signed in now is known to be the one the waiting commands were written for.
pub(crate) fn is_known(mtm: MainThreadMarker) -> bool {
    standing(mtm) == Standing::Theirs
}

/// What was kept, nothing where there is no file or it does not parse; an error where it cannot be read, as while
/// the iPhone is locked.
fn read(path: &std::path::Path) -> std::io::Result<Kept> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_else(|why| {
            diag::failed("parsing the kept iCloud account", &why);
            Kept::default()
        })),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(why) => Err(why),
    }
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/icloud-account.json"))
}

/// Asks iCloud which account is signed in and holds the waiting commands back when it is not theirs; where it is,
/// `theirs` runs, told whether they were held back until now.
pub(crate) fn check(cloud: &Cloud, theirs: fn(MainThreadMarker, bool)) {
    let question = MainThreadMarker::new()
        .and_then(|mtm| watch(mtm, Watch::ask))
        .unwrap_or_default();
    cloud.user(move |found| {
        let now = match found {
            Ok(now) => now,
            Err(why) => {
                diag::failed("asking for the iCloud account", &why);
                return;
            }
        };
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if watch(mtm, |watch| watch.is_latest(question)) == Some(true) {
                take(mtm, now.as_deref(), theirs);
            }
        });
    });
}

fn take(mtm: MainThreadMarker, now: Option<&str>, theirs: fn(MainThreadMarker, bool)) {
    let Some(path) = path() else { return };
    let kept = match read(&path) {
        Ok(kept) => kept,
        Err(why) => return diag::failed("reading the kept iCloud account", &why),
    };
    let empty = crate::outbox::path().is_none_or(|outbox| !outbox.exists());
    let next = kept.seen(now, empty);
    watch(mtm, |watch| watch.told(next.held()));
    if next != kept {
        let written = serde_json::to_vec(&next)
            .map_err(std::io::Error::other)
            .and_then(|bytes| ide_companion::outbox::write_atomic(&path, &bytes));
        if let Err(why) = written {
            diag::failed("keeping the iCloud account", &why);
        }
    }
    if !next.held() {
        theirs(mtm, kept.held());
    }
    if next.held() && !kept.held() {
        eprintln!("companion: the iCloud account changed; the waiting commands are held back");
        tell(mtm);
    }
}

/// Tells the user over whatever the app shows on top.
fn tell(mtm: MainThreadMarker) {
    let Some(top) = crate::ui_helpers::front(mtm) else {
        return;
    };
    crate::ui_helpers::alert(
        &top,
        t("iCloud-Konto gewechselt"),
        t(
            "Auf diesem iPhone ist jetzt ein anderes oder kein iCloud-Konto angemeldet. Nachrichten, die noch unterwegs waren, bleiben zurückgehalten, bis das bisherige Konto wieder angemeldet ist.",
        ),
    );
}
