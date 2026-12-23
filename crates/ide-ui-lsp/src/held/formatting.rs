//! The formatting jobs that run and what waits for them.

use std::cell::RefCell;
use std::collections::HashMap;

use ide_document::Revision;
use ide_ui_common::text_view::EditorSerial;

/// What runs after formatting the editor it is handed, such as saving.
pub(crate) type Waiting = Box<dyn FnOnce(EditorSerial)>;

/// A running formatting job of one editor.
pub(crate) struct Job {
    pub(crate) id: u64,
    pub(crate) revision: Revision,
    pub(crate) then: Option<Waiting>,
}

/// A job that ended: the revision it formats and what waited for it.
pub(crate) struct Ended {
    pub(crate) revision: Revision,
    pub(crate) then: Option<Waiting>,
}

/// The formatting jobs that run, by editor: a server's formatting, Prettier's, or ESLint's fixes before a save.
#[derive(Default)]
pub(crate) struct Formatting {
    pub(crate) jobs: RefCell<HashMap<EditorSerial, Job>>,
}

impl Formatting {
    /// Starts job `id` of the editor `serial` for its text at `revision`, in place of the job that ran: what waited
    /// for that one now waits for this one, before `then`. Whether anything waits for the job.
    pub(crate) fn start(&self, serial: EditorSerial, id: u64, revision: Revision, then: Option<Waiting>) -> bool {
        let mut jobs = self.jobs.borrow_mut();
        let earlier = jobs.remove(&serial).and_then(|job| job.then);
        let then: Option<Waiting> = match (earlier, then) {
            (Some(earlier), Some(then)) => Some(Box::new(move |serial| {
                earlier(serial);
                then(serial);
            })),
            (earlier, then) => earlier.or(then),
        };
        let waits = then.is_some();
        jobs.insert(serial, Job { id, revision, then });
        waits
    }

    /// Ends job `id` of the editor `serial`; `None` once a later job took its place, its editor closed or it ended.
    pub(crate) fn finish(&self, serial: EditorSerial, id: u64) -> Option<Ended> {
        let mut jobs = self.jobs.borrow_mut();
        if !jobs.get(&serial).is_some_and(|job| job.id == id) {
            return None;
        }
        jobs.remove(&serial).map(|job| Ended {
            revision: job.revision,
            then: job.then,
        })
    }

    /// The editor `serial` closed: its job ends unanswered, and what waited for it, which needs the editor, goes.
    pub(crate) fn forget(&self, serial: EditorSerial) {
        let job = self.jobs.borrow_mut().remove(&serial);
        drop(job);
    }
}
