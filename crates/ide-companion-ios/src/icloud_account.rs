//! The iCloud account the commands waiting on this iPhone were written for (E422): once another account, or none, is
//! signed in, they would reach other Macs or none, so they are held back and the user is told; an empty outbox, or the
//! first account coming back, ends that.

use serde::{Deserialize, Serialize};

#[cfg(target_os = "ios")]
pub(crate) use check::{check, holds_back};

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

#[cfg(target_os = "ios")]
mod check {
    use std::path::PathBuf;

    use dispatch2::DispatchQueue;
    use ide_cloud::Cloud;
    use objc2::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIWindowScene};
    use std::sync::atomic::{AtomicBool, Ordering};

    use splat_i18n::t;

    use super::Kept;

    /// Commands are held back.
    static HELD: AtomicBool = AtomicBool::new(false);

    /// Whether the commands that wait must not be sent, as the iCloud account changed since they were written.
    pub(crate) fn holds_back() -> bool {
        HELD.load(Ordering::Relaxed)
    }

    fn path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/icloud-account.json"))
    }

    /// Asks iCloud which account is signed in and holds the waiting commands back when it is not theirs.
    pub(crate) fn check(cloud: &Cloud) {
        cloud.user(|found| {
            let now = match found {
                Ok(now) => now,
                Err(why) => {
                    eprintln!("companion: the iCloud account is not known: {why}");
                    return;
                }
            };
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                take(mtm, now.as_deref());
            });
        });
    }

    fn take(mtm: MainThreadMarker, now: Option<&str>) {
        let Some(path) = path() else { return };
        let kept: Kept = (std::fs::read(&path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let empty = crate::outbox::path().is_none_or(|outbox| !outbox.exists());
        let next = kept.seen(now, empty);
        HELD.store(next.held(), Ordering::Relaxed);
        if next != kept {
            let written = serde_json::to_vec(&next)
                .map_err(std::io::Error::other)
                .and_then(|bytes| {
                    std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
                    std::fs::write(&path, bytes)
                });
            if let Err(why) = written {
                eprintln!("companion: the iCloud account was not kept: {why}");
            }
        }
        if kept.held() && !next.held() {
            crate::outbox::deliver::kick(mtm);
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
        crate::tap::alert(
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
