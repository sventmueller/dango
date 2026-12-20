//! What a tab last gave its outbox file, and who waits until the file holds it (E475). It knows neither the disk nor a
//! thread: the tab writes what [`Keeping::due`] asks for, one write after the other, and says how each went.

use std::collections::VecDeque;

use super::outbox::Saved;

/// Hears whether the outbox as it was when it asked is on the disk.
pub(crate) type Kept = Box<dyn FnOnce(bool)>;

/// What may be written.
#[derive(Default)]
enum Stand {
    /// The file was not read back yet, so that no write takes the place of what it held.
    #[default]
    Reading,
    /// What was written last.
    Written(Saved),
    /// The file holds what could be neither read nor put aside, so nothing takes its place.
    Refused,
    Closed,
}

#[derive(Default)]
pub(crate) struct Keeping {
    stand: Stand,
    /// The file may hold something else than `written`.
    stale: bool,
    /// The number of the last write.
    writes: u64,
    /// Who waits, with the write that has to be through.
    waiting: VecDeque<(u64, Kept)>,
}

impl Keeping {
    /// The tab took in what the file held.
    pub(crate) fn read_back(&mut self) {
        self.stand = Stand::Written(Saved::default());
        self.stale = true;
    }

    /// The file can be neither read nor put aside: nothing is written from now on, which whoever waited is to be told.
    #[must_use = "a prompt that cannot be kept goes back to the user"]
    pub(crate) fn refuse(&mut self) -> Vec<Kept> {
        self.stand = Stand::Refused;
        self.waiting.drain(..).map(|(_, done)| done).collect()
    }

    pub(crate) fn is_refused(&self) -> bool {
        matches!(self.stand, Stand::Refused)
    }

    /// Whether what the file held is still being read.
    pub(crate) fn is_reading(&self) -> bool {
        matches!(self.stand, Stand::Reading)
    }

    /// Has the next write happen in any case and tells `done` of it.
    pub(crate) fn wait(&mut self, done: Kept) {
        self.waiting.push_back((self.writes + 1, done));
    }

    /// The number of the write that brings `saved` to the file, where it is due: its prompts changed or, with
    /// `draft`, its draft, someone waits for it, or the last write failed.
    pub(crate) fn due(&mut self, saved: &Saved, draft: bool) -> Option<u64> {
        let Stand::Written(last) = &self.stand else {
            return None;
        };
        let waited = (self.waiting.back()).is_some_and(|(write, _)| *write > self.writes);
        let same = last.pending == saved.pending && (!draft || last.draft == saved.draft);
        if same && !waited && !self.stale {
            return None;
        }
        self.stand = Stand::Written(saved.clone());
        self.stale = false;
        self.writes += 1;
        Some(self.writes)
    }

    /// Takes in how the write `number` went; whoever waited for it, the first first, is to be told.
    #[must_use = "a prompt goes out only once its tab heard that it is kept"]
    pub(crate) fn wrote(&mut self, number: u64, kept: bool) -> Vec<Kept> {
        self.stale |= !kept && number == self.writes;
        let until = self.waiting.partition_point(|(write, _)| *write <= number);
        self.waiting.drain(..until).map(|(_, done)| done).collect()
    }

    /// The tab closes: nothing is written any more and nobody is told.
    pub(crate) fn close(&mut self) {
        self.stand = Stand::Closed;
        self.waiting.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::model::outbox::Draft;

    fn saved(draft: &str) -> Saved {
        Saved {
            draft: Draft {
                text: draft.into(),
                ..Draft::default()
            },
            ..Saved::default()
        }
    }

    type Heard = Rc<RefCell<Vec<(&'static str, bool)>>>;

    fn tells(heard: &Heard, who: &'static str) -> Kept {
        let heard = Rc::clone(heard);
        Box::new(move |kept| heard.borrow_mut().push((who, kept)))
    }

    #[test]
    fn who_waits_hears_of_the_first_write_after_it_asked_in_the_order_they_asked() {
        let (mut keeping, heard) = (Keeping::default(), Heard::default());
        keeping.wait(tells(&heard, "a"));
        assert_eq!(keeping.due(&saved(""), false), None, "the file was not read back yet");
        keeping.read_back();
        assert_eq!(keeping.due(&saved(""), false), Some(1));
        keeping.wait(tells(&heard, "b"));
        assert_eq!(
            keeping.due(&saved(""), false),
            Some(2),
            "someone waits though nothing changed"
        );
        for done in keeping.wrote(1, true) {
            done(true);
        }
        assert_eq!(*heard.borrow(), [("a", true)], "the second waits for its own write");
        for done in keeping.wrote(2, false) {
            done(false);
        }
        assert_eq!(*heard.borrow(), [("a", true), ("b", false)]);
    }

    #[test]
    fn nothing_takes_the_place_of_a_file_that_cannot_be_read_and_who_waits_hears_so() {
        let (mut keeping, heard) = (Keeping::default(), Heard::default());
        keeping.wait(tells(&heard, "a"));
        for done in keeping.refuse() {
            done(false);
        }
        assert_eq!(*heard.borrow(), [("a", false)]);
        assert!(keeping.is_refused() && !keeping.is_reading());
        assert_eq!(keeping.due(&saved("typed"), true), None);
    }

    #[test]
    fn a_file_the_last_write_failed_on_is_written_again_though_nothing_changed() {
        let mut keeping = Keeping::default();
        keeping.read_back();
        assert_eq!(keeping.due(&saved("typed"), true), Some(1));
        assert_eq!(keeping.due(&saved("typed"), true), None);
        assert!(keeping.wrote(1, false).is_empty());
        assert_eq!(keeping.due(&saved("typed"), true), Some(2));
        assert!(keeping.wrote(2, true).is_empty());
        assert_eq!(
            keeping.due(&saved("more"), false),
            None,
            "a draft alone waits for the pause in typing"
        );
    }
}
