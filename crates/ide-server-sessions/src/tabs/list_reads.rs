//! When the list of a remote workspace's tabs is read again, and whether one that came is still the newest.

/// The reads of one remote workspace's list, one at a time, so an older list never follows a newer one.
#[derive(Debug, Default)]
pub struct ListReads {
    /// The read on its way, with the bindings' [`super::Bindings::epoch`] as it went out.
    under_way: Option<(u64, u64)>,
    /// Another is due once that one, or the starts whose answers are on the way, are over.
    is_due: bool,
}

/// What becomes of a list that came.
#[derive(Debug, PartialEq, Eq)]
pub enum Came {
    /// It is the newest.
    Follow,
    /// Tabs were bound or started since it was asked for, so it is read again.
    Again,
    /// It belongs to a read nobody waits for any more.
    Late,
}

impl ListReads {
    /// Starts the read `turn` at the bindings' `epoch`; `false` while it has to wait.
    pub fn begin(&mut self, turn: u64, epoch: u64, is_busy: bool) -> bool {
        self.is_due = is_busy || self.under_way.is_some();
        if !self.is_due {
            self.under_way = Some((turn, epoch));
        }
        !self.is_due
    }

    /// What becomes of the list the read `turn` brought, the bindings being at `epoch` now.
    pub fn end(&mut self, turn: u64, epoch: u64, is_busy: bool) -> Came {
        match self.under_way {
            Some((waited, asked_at)) if waited == turn => {
                self.under_way = None;
                if asked_at == epoch && !is_busy {
                    return Came::Follow;
                }
                self.is_due = true;
                Came::Again
            }
            _ => Came::Late,
        }
    }

    /// Whether another read is due and none under way, which is noted as taken.
    pub fn take_due(&mut self) -> bool {
        self.under_way.is_none() && std::mem::take(&mut self.is_due)
    }

    /// Whether a list is on its way.
    pub fn is_under_way(&self) -> bool {
        self.under_way.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_asked_for_before_a_newer_one_is_never_followed_after_it() {
        let mut reads = ListReads::default();
        assert!(reads.begin(1, 5, false));
        assert!(!reads.begin(2, 5, false), "one at a time");
        assert!(reads.is_due, "and the other after it");
        assert_eq!(reads.end(1, 5, false), Came::Follow);
        assert!(reads.begin(3, 5, false));
        assert_eq!(reads.end(1, 5, false), Came::Late);
        assert_eq!(reads.end(3, 6, false), Came::Again, "a tab was bound since");
        assert!(reads.is_due);
    }

    #[test]
    fn a_list_waits_for_the_starts_whose_answers_are_on_the_way() {
        let mut reads = ListReads::default();
        assert!(!reads.begin(1, 5, true));
        assert!(reads.is_due && reads.under_way.is_none());
        assert!(reads.begin(2, 5, false));
        assert_eq!(reads.end(2, 5, true), Came::Again);
    }

    #[test]
    fn a_read_for_a_workspace_listed_anew_is_late() {
        let mut anew = ListReads::default();
        assert_eq!(anew.end(1, 5, false), Came::Late);
    }
}
