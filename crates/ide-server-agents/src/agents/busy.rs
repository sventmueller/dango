//! Which of the server's sessions work, read on the registry's thread, so the calls before the question count (E454).

use ide_session::SessionId;

use super::queue::{Kind, Queued};
use super::sessions::Session;
use super::{Agents, Book};

/// Where the names of the working sessions go; dropped when the registry's thread did not take the question.
pub type Names = Box<dyn FnOnce(Vec<String>) + Send>;

impl Agents {
    /// Hands `done` the names of the sessions that work: a turn or the checkpoint around it, a prompt that waits, or
    /// delegated work; also those that ended while a checkpoint still takes a turn's end in.
    pub fn working(&self, done: Names) {
        self.post(Queued::plain(Kind::Request(0), Box::new(move |book| done(names(book)))));
    }

    /// Hands `done` whether session `id` works, as [`Agents::working`] counts.
    pub fn works(&self, id: u64, done: Box<dyn FnOnce(bool) + Send>) {
        let session = SessionId::new(id);
        let job = Queued::plain(Kind::Request(0), Box::new(move |book| done(works(book, session))));
        self.post(job.of(session));
    }
}

fn works(book: &Book, session: SessionId) -> bool {
    (book.registry.get(session)).is_some_and(|driver| {
        driver.is_working()
            || (!driver.is_ended() && driver.thread().busy())
            || book.jobs.is_paused(session)
            || (book.sessions.get(session)).is_some_and(Session::is_finishing)
    })
}

fn names(book: &Book) -> Vec<String> {
    (book.registry.ids().into_iter())
        .filter_map(|session| {
            let driver = book.registry.get(session)?;
            works(book, session).then(|| crate::name_of(driver.thread()))
        })
        .chain(book.sessions.all_closing().map(super::checkpoints::Closing::name))
        .collect()
}
