//! Which query the rows of Open Quickly answer, and the Return that came before they did.

use std::cell::Cell;

#[derive(Default)]
pub(super) struct Turns {
    /// Counts queries, so a late answer to an older one is dropped.
    asked: Cell<u64>,
    /// The query whose rows show; 0 while the list is empty.
    shown: Cell<u64>,
    /// Whether Return waits for the rows of the query sent last.
    waits: Cell<bool>,
}

impl Turns {
    /// The number of the query sent now.
    pub(super) fn ask(&self) -> u64 {
        self.asked.set(self.asked.get() + 1);
        self.asked.get()
    }

    /// Whether `query` is the one sent last.
    pub(super) fn is_current(&self, query: u64) -> bool {
        self.asked.get() == query
    }

    /// Return was pressed: whether the rows on show answer the query sent last, else it waits for those that do.
    pub(super) fn returned(&self) -> bool {
        let ready = self.shown.get() == self.asked.get();
        self.waits.set(!ready);
        ready
    }

    /// The answer to the query sent last shows, with rows or without; whether a Return that waited opens the first.
    pub(super) fn answered(&self, rows: bool) -> bool {
        self.shown.set(if rows { self.asked.get() } else { 0 });
        rows && self.waits.take()
    }

    /// The user went on, so a Return that waits is no longer meant.
    pub(super) fn forget(&self) {
        self.waits.set(false);
    }

    /// The panel closed: what was asked is of no use any more.
    pub(super) fn end(&self) {
        self.forget();
        self.ask();
    }
}

#[cfg(test)]
mod tests {
    use super::Turns;

    #[test]
    fn return_acts_at_once_on_the_rows_of_the_query_typed_last() {
        let turns = Turns::default();
        turns.ask();
        assert!(!turns.answered(true));
        assert!(turns.returned());
    }

    #[test]
    fn return_before_the_answer_waits_for_it_and_acts_once() {
        let turns = Turns::default();
        turns.ask();
        turns.answered(true);
        turns.ask();
        assert!(!turns.returned(), "the rows still answer the query before");
        assert!(turns.answered(true));
        assert!(!turns.answered(true));
    }

    #[test]
    fn return_waits_past_an_empty_answer_and_a_query_asked_again() {
        let turns = Turns::default();
        turns.ask();
        assert!(!turns.returned());
        assert!(!turns.answered(false));
        assert!(!turns.returned(), "there is nothing to open yet");
        turns.ask();
        assert!(turns.answered(true));
    }

    #[test]
    fn going_on_forgets_the_return() {
        let turns = Turns::default();
        turns.ask();
        turns.returned();
        turns.forget();
        assert!(!turns.answered(true));
    }

    #[test]
    fn closing_drops_the_answers_and_the_return() {
        let turns = Turns::default();
        let query = turns.ask();
        turns.returned();
        turns.end();
        assert!(!turns.is_current(query));
        turns.ask();
        assert!(!turns.answered(true));
    }
}
