//! How far sending a draft got, by which its tab knows whether the user can write in it.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Sending {
    #[default]
    No,
    /// The user pressed the button and nobody said yet what came of it.
    Runs,
    /// The server gave no good answer, so only the draft as it is read next tells whether it left.
    Unknown,
}

impl Sending {
    /// Whether what the user would write now could be lost.
    pub(super) fn locks(self) -> bool {
        self != Sending::No
    }

    /// After a call that failed, `waited` where that was the one before the send, which then never went.
    pub(super) fn failed(self, waited: bool) -> Sending {
        match self {
            Sending::Runs if waited => Sending::No,
            Sending::Runs => Sending::Unknown,
            other => other,
        }
    }

    /// After the draft was read, which was asked for `then`.
    pub(super) fn read(self, then: Sending) -> Sending {
        if (self, then) == (Sending::Unknown, Sending::Unknown) {
            Sending::No
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_writes_in_a_draft_until_it_is_known_what_came_of_sending_it() {
        assert!(!Sending::No.locks() && Sending::Runs.locks());
        assert!(!Sending::Runs.failed(true).locks(), "it never went");
        let unknown = Sending::Runs.failed(false);
        assert!(unknown.locks());
        assert!(unknown.read(Sending::Runs).locks(), "read before it failed");
        assert!(!unknown.read(unknown).locks());
        assert!(Sending::Runs.read(unknown).locks(), "the user sent it again meanwhile");
        assert_eq!(Sending::No.failed(false), Sending::No);
    }
}
