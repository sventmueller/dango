//! The iCloud account the commands waiting on this iPhone were written for (E422): once another account, or none, is
//! signed in, they would reach other Macs or none, so they are held back and the user is told; an empty outbox, or the
//! first account coming back, ends that.

use std::cell::Cell;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "ios")]
pub(crate) use check::{check, holds_back, is_known};

/// The account the waiting commands belong to, as kept in the app's data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    /// The name of the account's user record, which tells accounts apart and names no person.
    account: Option<String>,
    held: bool,
}

impl Kept {
    /// What follows from seeing account `now` signed in, `None` for none, while the outbox is `empty` or not.
    pub(crate) fn seen(&self, now: Option<&str>, empty: bool) -> Kept {
        let follow = Kept {
            account: now.map(str::to_owned),
            held: false,
        };
        match &self.account {
            None => follow,
            Some(was) if Some(was.as_str()) == now => follow,
            Some(_) if empty => follow,
            Some(_) => Kept {
                account: self.account.clone(),
                held: true,
            },
        }
    }

    pub(crate) fn held(&self) -> bool {
        self.held
    }
}

/// What this run knows of the account signed in now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Nobody looked yet, not even at what the last run kept.
    #[default]
    Unread,
    /// iCloud has not said, so nothing that waited may be written there yet.
    Unknown,
    /// It is the one the waiting commands were written for.
    Theirs,
    Held,
}

/// The account's [`Standing`] in this run; only the latest question to iCloud counts, as the account may change while an
/// earlier one is under way.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    standing: Cell<Standing>,
    asked: Cell<u64>,
}

impl Watch {
    /// Where it stands; `held` tells at first whether the last run held the commands back.
    pub(crate) fn standing(&self, held: impl FnOnce() -> bool) -> Standing {
        if self.standing.get() == Standing::Unread {
            self.standing
                .set(if held() { Standing::Held } else { Standing::Unknown });
        }
        self.standing.get()
    }

    /// iCloud is asked again; the question's number.
    pub(crate) fn ask(&self) -> u64 {
        if self.standing.get() == Standing::Theirs {
            self.standing.set(Standing::Unknown);
        }
        self.asked.set(self.asked.get() + 1);
        self.asked.get()
    }

    pub(crate) fn is_latest(&self, question: u64) -> bool {
        self.asked.get() == question
    }

    pub(crate) fn told(&self, held: bool) {
        self.standing.set(if held { Standing::Held } else { Standing::Theirs });
    }
}

#[cfg(target_os = "ios")]
mod check {
    use std::path::PathBuf;

    use dispatch2::DispatchQueue;
    use ide_cloud::Cloud;
    use objc2::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIWindowScene};
    use splat_i18n::t;

    use super::{Kept, Standing, Watch};
    use crate::app::with_outbox;

    fn watch<T>(mtm: MainThreadMarker, f: impl FnOnce(&Watch) -> T) -> Option<T> {
        with_outbox(mtm, |store| f(&store.account))
    }

    fn standing(mtm: MainThreadMarker) -> Standing {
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
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
            Err(why) => Err(why),
        }
    }

    fn path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/icloud-account.json"))
    }

    /// Asks iCloud which account is signed in and holds the waiting commands back when it is not theirs.
    pub(crate) fn check(cloud: &Cloud) {
        let question = MainThreadMarker::new()
            .and_then(|mtm| watch(mtm, Watch::ask))
            .unwrap_or_default();
        cloud.user(move |found| {
            let now = match found {
                Ok(now) => now,
                Err(why) => {
                    eprintln!("companion: the iCloud account is not known: {why}");
                    return;
                }
            };
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                if watch(mtm, |watch| watch.is_latest(question)) == Some(true) {
                    take(mtm, now.as_deref());
                }
            });
        });
    }

    fn take(mtm: MainThreadMarker, now: Option<&str>) {
        let Some(path) = path() else { return };
        let kept = match read(&path) {
            Ok(kept) => kept,
            Err(why) => return eprintln!("companion: the iCloud account the commands wait for is not known: {why}"),
        };
        let empty = crate::outbox::path().is_none_or(|outbox| !outbox.exists());
        let next = kept.seen(now, empty);
        watch(mtm, |watch| watch.told(next.held()));
        if next != kept {
            let written = serde_json::to_vec(&next)
                .map_err(std::io::Error::other)
                .and_then(|bytes| ide_companion::outbox::write_atomic(&path, &bytes));
            if let Err(why) = written {
                eprintln!("companion: the iCloud account was not kept: {why}");
            }
        }
        if kept.held() && !next.held() {
            crate::outbox::deliver::kick(mtm);
        } else if !next.held() {
            crate::outbox::deliver::pump(mtm);
        }
        if next.held() && !kept.held() {
            eprintln!("companion: the iCloud account changed; the waiting commands are held back");
            tell(mtm);
        }
    }

    /// Tells the user over whatever the app shows on top.
    fn tell(mtm: MainThreadMarker) {
        let scenes = UIApplication::sharedApplication(mtm).connectedScenes();
        let root = (scenes.iter())
            .filter_map(|scene| scene.downcast::<UIWindowScene>().ok())
            .flat_map(|scene| scene.windows().to_vec())
            .find_map(|window| window.rootViewController());
        let Some(mut top) = root else { return };
        while let Some(next) = top.presentedViewController() {
            top = next;
        }
        crate::ui_helpers::alert(
            &top,
            t("iCloud-Konto gewechselt"),
            t(
                "Auf diesem iPhone ist jetzt ein anderes oder kein iCloud-Konto angemeldet. Nachrichten, die noch unterwegs waren, bleiben zurückgehalten, bis das bisherige Konto wieder angemeldet ist.",
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_counts_as_known_before_icloud_said_whose_account_it_is() {
        let watch = Watch::default();
        assert_eq!(watch.standing(|| false), Standing::Unknown);
        let first = watch.ask();
        let second = watch.ask();
        assert!(
            !watch.is_latest(first) && watch.is_latest(second),
            "the account may have changed since"
        );
        watch.told(false);
        assert_eq!(watch.standing(|| true), Standing::Theirs);
        watch.ask();
        assert_eq!(watch.standing(|| false), Standing::Unknown, "asked again");
        watch.told(true);
        watch.ask();
        assert_eq!(
            watch.standing(|| false),
            Standing::Held,
            "held until it is known to be theirs"
        );
        assert_eq!(
            Watch::default().standing(|| true),
            Standing::Held,
            "the last run held them"
        );
    }

    #[test]
    fn another_account_holds_the_waiting_commands_back_until_none_wait_or_the_first_returns() {
        let first = Kept::default().seen(Some("_a"), false);
        assert!(!first.held(), "the first account seen");
        assert_eq!(first.seen(Some("_a"), false), first);
        let other = first.seen(Some("_b"), false);
        assert!(other.held());
        assert!(first.seen(None, false).held(), "signed out");
        assert_eq!(other.seen(Some("_a"), false), first, "the first account came back");
        let emptied = other.seen(Some("_b"), true);
        assert!(!emptied.held());
        assert_eq!(
            emptied.seen(Some("_b"), false),
            emptied,
            "the new account is the one now"
        );
    }
}
