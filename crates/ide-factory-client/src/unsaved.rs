//! What the app changed in the drafts of a folder until its server has it: a draft typed or thrown away while the server
//! is away reaches it once it is back, and until then the drafts read as the app knows them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ide_agent_host::reach::Unreached;
use ide_leitstand::model::draft::Draft;
use ide_leitstand::wire::Call;

/// A draft by its folder and id.
type Id = (PathBuf, String);

/// The last change to each draft its server has not confirmed.
#[derive(Default)]
pub(crate) struct Unsaved(RefCell<Changes>);

#[derive(Default)]
struct Changes {
    by_draft: BTreeMap<Id, Pending>,
    /// Drafts on their way to become an order, which a change sent after the start would bring back.
    starting: BTreeSet<Id>,
    next: u64,
}

struct Pending {
    number: u64,
    change: Change,
    sent: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    Save(Box<Draft>),
    Discard,
}

impl Change {
    /// Makes the change to draft `id` in `drafts`.
    pub(crate) fn make(&self, id: &str, drafts: &mut Vec<Draft>) {
        match self {
            Change::Save(draft) => match drafts.iter_mut().find(|kept| kept.id() == id) {
                Some(kept) => kept.clone_from(draft),
                None => drafts.push(Draft::clone(draft)),
            },
            Change::Discard => drafts.retain(|kept| kept.id() != id),
        }
    }

    pub(crate) fn call(self, (root, draft): Id) -> Call {
        match self {
            Change::Save(draft) => Call::SaveDraft { root, draft: *draft },
            Change::Discard => Call::DiscardDraft { root, draft },
        }
    }
}

impl Unsaved {
    /// Notes `change` to draft `id` of `root` in place of one before it.
    pub(crate) fn put(&self, root: &Path, id: &str, change: Change) {
        let mut changes = self.0.borrow_mut();
        changes.next += 1;
        let pending = Pending {
            number: changes.next,
            change,
            sent: false,
        };
        changes.by_draft.insert((root.to_path_buf(), id.to_string()), pending);
    }

    /// The changes to drafts of `root` that are to go out now, which count as sent from here on.
    pub(crate) fn take(&self, root: &Path) -> Vec<(Id, u64, Change)> {
        let mut changes = self.0.borrow_mut();
        let Changes { by_draft, starting, .. } = &mut *changes;
        (by_draft.iter_mut())
            .filter(|(id, pending)| id.0 == root && !pending.sent && !starting.contains(*id))
            .map(|(id, pending)| {
                pending.sent = true;
                (id.clone(), pending.number, pending.change.clone())
            })
            .collect()
    }

    /// Change `number` to draft `id` got `answer`; whether it is to go out again in a while.
    pub(crate) fn answered(&self, id: &Id, number: u64, answer: Result<(), Unreached>) -> bool {
        let mut changes = self.0.borrow_mut();
        let Some(pending) = changes.by_draft.get_mut(id).filter(|p| p.number == number) else {
            return false;
        };
        match answer {
            Ok(()) => {
                changes.by_draft.remove(id);
                false
            }
            Err(Unreached::Unanswered | Unreached::Unreachable) => {
                pending.sent = false;
                true
            }
            Err(_) => false,
        }
    }

    /// Draft `id` of `root` is about to start as an order.
    pub(crate) fn starts(&self, root: &Path, id: &str) {
        let id = (root.to_path_buf(), id.to_string());
        self.0.borrow_mut().starting.insert(id);
    }

    /// The start of draft `id` of `root` was `taken` by the server, which has the draft whole then, or not.
    pub(crate) fn started(&self, root: &Path, id: &str, taken: bool) {
        let id = (root.to_path_buf(), id.to_string());
        let mut changes = self.0.borrow_mut();
        changes.starting.remove(&id);
        if taken {
            changes.by_draft.remove(&id);
        }
    }

    /// The server came or went, so every change it has not confirmed goes out once more.
    pub(crate) fn resend(&self) {
        for pending in self.0.borrow_mut().by_draft.values_mut() {
            pending.sent = false;
        }
    }

    /// The drafts of `root` as the app knows them, where the server says `drafts`.
    pub(crate) fn over(&self, root: &Path, mut drafts: Vec<Draft>) -> Vec<Draft> {
        for ((folder, id), pending) in &self.0.borrow().by_draft {
            if folder == root {
                pending.change.make(id, &mut drafts);
            }
        }
        drafts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(id: &str, title: &str) -> Draft {
        let mut draft = Draft::new(id, 1);
        draft.set_texts(title, "");
        draft
    }

    fn root() -> &'static Path {
        Path::new("/w")
    }

    #[test]
    fn a_change_shows_until_the_server_took_it_and_goes_out_again_where_it_did_not_answer() {
        let unsaved = Unsaved::default();
        unsaved.put(root(), "d-1", Change::Save(Box::new(draft("d-1", "typed"))));
        unsaved.put(root(), "d-2", Change::Discard);
        let server = vec![draft("d-1", "before"), draft("d-2", "thrown away")];
        assert_eq!(unsaved.over(root(), server.clone()), [draft("d-1", "typed")]);
        assert_eq!(unsaved.over(Path::new("/other"), server.clone()), server);

        let sent = unsaved.take(root());
        assert_eq!(sent.len(), 2);
        assert!(unsaved.take(root()).is_empty(), "each goes out once");
        let (typed, thrown) = (&sent[0], &sent[1]);
        assert!(unsaved.answered(&typed.0, typed.1, Err(Unreached::Unanswered)));
        assert!(!unsaved.answered(&thrown.0, thrown.1, Ok(())));
        assert_eq!(unsaved.take(root()).len(), 1);
        assert!(!unsaved.answered(&typed.0, typed.1, Err(Unreached::Mismatch)));
        assert!(unsaved.take(root()).is_empty(), "the same server says the same again");
        unsaved.resend();
        assert_eq!(unsaved.take(root()).len(), 1);
    }

    #[test]
    fn the_answer_to_an_older_text_leaves_the_newer_one_to_be_sent() {
        let unsaved = Unsaved::default();
        unsaved.put(root(), "d-1", Change::Save(Box::new(draft("d-1", "first"))));
        let first = unsaved.take(root()).remove(0);
        unsaved.put(root(), "d-1", Change::Save(Box::new(draft("d-1", "second"))));
        assert!(!unsaved.answered(&first.0, first.1, Ok(())));
        assert_eq!(
            unsaved.take(root())[0].2,
            Change::Save(Box::new(draft("d-1", "second")))
        );
    }

    #[test]
    fn a_draft_that_started_is_not_brought_back_by_an_unsent_change() {
        let unsaved = Unsaved::default();
        unsaved.put(root(), "d-1", Change::Save(Box::new(draft("d-1", "typed"))));
        unsaved.starts(root(), "d-1");
        assert!(unsaved.take(root()).is_empty());
        unsaved.started(root(), "d-1", false);
        assert_eq!(unsaved.take(root()).len(), 1, "a start not taken leaves the draft");
        unsaved.resend();
        unsaved.starts(root(), "d-1");
        unsaved.started(root(), "d-1", true);
        assert!(unsaved.take(root()).is_empty());
        assert!(unsaved.over(root(), Vec::new()).is_empty());
    }
}
