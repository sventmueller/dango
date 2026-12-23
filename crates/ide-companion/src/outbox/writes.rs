//! Which prompts the outbox's file holds once a write ended. Each write carries the whole outbox, so a later one also
//! carries the prompts added before it: one whose own write failed is lost only once no later write can bring it.

/// What the end of a write means for the prompts that wait for one.
#[derive(Debug, PartialEq, Eq)]
pub enum Landing<T> {
    /// The file holds these.
    Kept(Vec<T>),
    /// The file holds none of these, and no write under way brings them; the latest first, as they are taken back.
    Lost(Vec<T>),
    /// A later write decides.
    Open,
}

/// The writes of the outbox's file, which end in the order they began.
#[derive(Debug)]
pub struct Writes<T> {
    last: u64,
    waiting: Vec<(u64, T)>,
}

impl<T> Default for Writes<T> {
    fn default() -> Writes<T> {
        Writes {
            last: 0,
            waiting: Vec::new(),
        }
    }
}

impl<T> Writes<T> {
    /// A write begins, the first with `added`, if it brings a prompt; its number.
    pub fn begin(&mut self, added: Option<T>) -> u64 {
        self.last += 1;
        self.waiting.extend(added.map(|added| (self.last, added)));
        self.last
    }

    /// Write `number` ended and `landed` or not.
    pub fn ended(&mut self, number: u64, landed: bool) -> Landing<T> {
        if !landed && number < self.last {
            return Landing::Open;
        }
        let (done, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(at, _)| *at <= number);
        self.waiting = left;
        let done = done.into_iter().map(|(_, added)| added);
        if landed {
            Landing::Kept(done.collect())
        } else {
            Landing::Lost(done.rev().collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_whose_write_failed_is_kept_by_the_next_one_that_lands() {
        let mut writes = Writes::default();
        let (a, b) = (writes.begin(Some("a")), writes.begin(Some("b")));
        assert_eq!(writes.ended(a, false), Landing::Open, "the write of b carries a too");
        assert_eq!(writes.ended(b, true), Landing::Kept(vec!["a", "b"]));
    }

    #[test]
    fn prompts_are_lost_together_once_the_last_write_failed() {
        let mut writes = Writes::default();
        let (a, b) = (writes.begin(Some("a")), writes.begin(Some("b")));
        assert_eq!(writes.ended(a, false), Landing::Open);
        assert_eq!(writes.ended(b, false), Landing::Lost(vec!["b", "a"]));
        let plain = writes.begin(None);
        assert_eq!(writes.ended(plain, true), Landing::Kept(vec![]), "told once");
    }

    #[test]
    fn a_write_that_landed_says_nothing_of_a_later_prompt() {
        let mut writes = Writes::default();
        let (a, b) = (writes.begin(Some("a")), writes.begin(Some("b")));
        assert_eq!(writes.ended(a, true), Landing::Kept(vec!["a"]));
        assert_eq!(writes.ended(b, false), Landing::Lost(vec!["b"]));
    }
}
