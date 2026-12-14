//! The life of one navigation request (going to a definition, listing the uses of a symbol, the menu of a file's
//! symbols) from the question to the server until its answer shows, so that an answer that comes too late changes
//! nothing (E316).

use ide_document::Revision;
use ide_lsp::Ticket;

use crate::EditorSerial;

/// Tells one search apart from every other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SearchId(u64);

/// What a search is about: the editor that asked, and the revision of its document then, the search's generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) serial: EditorSerial,
    pub(crate) revision: Revision,
}

/// The asking editor as it is when an answer comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Now {
    /// The revision of its document.
    pub(crate) revision: Revision,
    /// Whether its tab is in front in a window.
    pub(crate) in_view: bool,
}

/// How a search ended; each ends exactly once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Its answer shows: the place it went to, the list or the menu.
    Shown,
    /// The server found nothing.
    Empty,
    /// The server could not be asked or failed to answer, or preparing its answer panicked.
    Error,
    /// No lane had room to prepare the answer.
    Overloaded,
    /// The document changed, or the editor went out of view or closed, before the answer showed.
    Stale,
    /// A newer search took its place.
    Aborted,
}

/// A search that just ended.
#[derive(Debug)]
pub(crate) struct Ended {
    pub(crate) ending: Ending,
    /// Its request to the server, which may still be on its way.
    pub(crate) ticket: Option<Ticket>,
}

/// The search running, at most one: a newer one aborts it.
#[derive(Debug, Default)]
pub(crate) struct Searches {
    last: u64,
    running: Option<Running>,
}

#[derive(Debug)]
struct Running {
    id: SearchId,
    asked: Asked,
    ticket: Option<Ticket>,
}

impl Searches {
    /// Whether a search waits for its answer.
    #[cfg(feature = "selftest")]
    pub(crate) fn running(&self) -> bool {
        self.running.is_some()
    }

    /// Starts a search about `asked`; the one running before ends as aborted.
    pub(crate) fn begin(&mut self, asked: Asked) -> (SearchId, Option<Ended>) {
        let aborted = self.running.take().map(|r| ended(r, Ending::Aborted));
        self.last += 1;
        let id = SearchId(self.last);
        self.running = Some(Running {
            id,
            asked,
            ticket: None,
        });
        (id, aborted)
    }

    /// Keeps the server request of search `id`, so that ending the search cancels it; hands the ticket back when
    /// the search ended already.
    pub(crate) fn hold(&mut self, id: SearchId, ticket: Ticket) -> Option<Ticket> {
        match self.running.as_mut().filter(|r| r.id == id) {
            Some(running) => {
                running.ticket = Some(ticket);
                None
            }
            None => Some(ticket),
        }
    }

    /// Whether an answer to search `id` still counts, given the asking editor `now`, `None` when it closed. `Err`
    /// when it does not: with the search when that ended it now, empty when it had ended before.
    pub(crate) fn check(&mut self, id: SearchId, now: Option<Now>) -> Result<(), Option<Ended>> {
        let Some(running) = self.running.as_ref().filter(|r| r.id == id) else {
            return Err(None);
        };
        let fits = now.is_some_and(|now| now.in_view && now.revision == running.asked.revision);
        if fits { Ok(()) } else { Err(self.end(id, Ending::Stale)) }
    }

    /// Ends search `id` as `ending`, unless it ended before.
    pub(crate) fn end(&mut self, id: SearchId, ending: Ending) -> Option<Ended> {
        if self.running.as_ref().is_none_or(|r| r.id != id) {
            return None;
        }
        self.running.take().map(|r| ended(r, ending))
    }

    /// Ends the search of the editor `serial`, if one runs, as `ending`.
    pub(crate) fn end_for(&mut self, serial: EditorSerial, ending: Ending) -> Option<Ended> {
        let id = self.running.as_ref().filter(|r| r.asked.serial == serial)?.id;
        self.end(id, ending)
    }
}

fn ended(running: Running, ending: Ending) -> Ended {
    Ended {
        ending,
        ticket: running.ticket,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(serial: EditorSerial, revision: u64) -> Asked {
        Asked {
            serial,
            revision: Revision::new(revision),
        }
    }

    fn now(revision: u64, in_view: bool) -> Option<Now> {
        Some(Now {
            revision: Revision::new(revision),
            in_view,
        })
    }

    fn ending(ended: Option<Ended>) -> Option<Ending> {
        ended.map(|e| e.ending)
    }

    #[test]
    fn an_answer_to_an_unchanged_editor_in_view_counts_and_the_search_ends_once() {
        let mut searches = Searches::default();
        let (id, before) = searches.begin(asked(ide_ui_common::text_view::new_serial(), 3));
        assert!(before.is_none());
        assert!(searches.check(id, now(3, true)).is_ok());
        assert!(
            searches.check(id, now(3, true)).is_ok(),
            "a preparing search is checked again before it shows"
        );
        assert_eq!(ending(searches.end(id, Ending::Shown)), Some(Ending::Shown));
        assert!(searches.end(id, Ending::Shown).is_none());
        assert!(searches.end(id, Ending::Error).is_none());
        assert!(matches!(searches.check(id, now(3, true)), Err(None)));
    }

    #[test]
    fn a_late_answer_after_new_input_a_tab_switch_or_a_closed_editor_has_no_effect() {
        let serial = ide_ui_common::text_view::new_serial();
        for later in [now(4, true), now(3, false), None] {
            let mut searches = Searches::default();
            let (id, _) = searches.begin(asked(serial, 3));
            let Err(stale) = searches.check(id, later) else {
                panic!("the answer to revision 3 counted for {later:?}");
            };
            assert_eq!(ending(stale), Some(Ending::Stale));
            assert!(
                matches!(searches.check(id, now(3, true)), Err(None)),
                "a stale search stays ended"
            );
            assert!(searches.end(id, Ending::Shown).is_none());
        }
    }

    #[test]
    fn a_newer_search_aborts_the_older_whose_answers_then_count_for_nothing() {
        let mut searches = Searches::default();
        let first_editor = ide_ui_common::text_view::new_serial();
        let (first, _) = searches.begin(asked(first_editor, 1));
        let (second, aborted) = searches.begin(asked(ide_ui_common::text_view::new_serial(), 7));
        assert_ne!(first, second);
        assert_eq!(ending(aborted), Some(Ending::Aborted));
        assert!(matches!(searches.check(first, now(1, true)), Err(None)));
        assert!(searches.end(first, Ending::Shown).is_none());
        assert!(
            searches.end_for(first_editor, Ending::Stale).is_none(),
            "the older editor no longer has a search"
        );
        assert!(searches.check(second, now(7, true)).is_ok());
    }

    #[test]
    fn an_edit_or_a_closed_editor_ends_its_search_before_the_answer_comes() {
        let mut searches = Searches::default();
        let serial = ide_ui_common::text_view::new_serial();
        let (id, _) = searches.begin(asked(serial, 2));
        assert!(
            searches
                .end_for(ide_ui_common::text_view::new_serial(), Ending::Stale)
                .is_none()
        );
        assert_eq!(ending(searches.end_for(serial, Ending::Stale)), Some(Ending::Stale));
        assert!(searches.end_for(serial, Ending::Stale).is_none());
        assert!(matches!(searches.check(id, now(2, true)), Err(None)));
    }
}
