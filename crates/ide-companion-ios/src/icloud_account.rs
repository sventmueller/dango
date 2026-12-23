//! The iCloud account the commands waiting on this iPhone were written for (E422): once another account, or none, is
//! signed in, they would reach other Macs or none, so they are held back and the user is told; an empty outbox, or the
//! first account coming back, ends that.

use std::cell::Cell;

use serde::{Deserialize, Serialize};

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
