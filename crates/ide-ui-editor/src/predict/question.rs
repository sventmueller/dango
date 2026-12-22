//! The life of one question to a provider (E316), without AppKit: who asked, for which revision and selection of
//! which file, how to stop it, and that it ends exactly once. An answer counts only while its question is the one
//! under way and the document still stands where it was asked; anything later has no effect.

use std::ops::Range;
use std::path::PathBuf;

use ide_document::Revision;
use ide_predict::{Cancel, Error, Prediction, Reply};

/// Where a question was asked: the file, its revision and the selection in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) path: PathBuf,
    pub(crate) revision: Revision,
    pub(crate) selection: Range<usize>,
}

/// The question under way in one editor.
#[derive(Debug)]
struct Question {
    id: u64,
    asked: Asked,
    cancel: Cancel,
}

/// The questions of one editor: at most one under way, each ended by its answer or by an abort, never both.
#[derive(Debug, Default)]
pub(crate) struct Questions {
    current: Option<Question>,
}

impl Questions {
    /// Starts question `id` for `asked`, aborting the one under way; how to stop the new one.
    pub(crate) fn start(&mut self, id: u64, asked: Asked) -> Cancel {
        self.abort();
        let cancel = Cancel::new();
        self.current = Some(Question {
            id,
            asked,
            cancel: cancel.clone(),
        });
        cancel
    }

    /// Stops the question under way, whose answer then has no effect; whether there was one.
    pub(crate) fn abort(&mut self) -> bool {
        let Some(question) = self.current.take() else {
            return false;
        };
        question.cancel.cancel();
        true
    }

    /// The answer to question `id` came: ends it and says where it was asked, or `None` when the question was aborted
    /// or another one followed it.
    pub(crate) fn finish(&mut self, id: u64) -> Option<Asked> {
        if self.current.as_ref().is_none_or(|question| question.id != id) {
            return None;
        }
        self.current.take().map(|question| question.asked)
    }

    /// Whether a question is under way.
    #[cfg(test)]
    pub(crate) fn asking(&self) -> bool {
        self.current.is_some()
    }
}

/// `answer` wrapped so that it runs exactly once: with what the provider said, or with [`Error::Cancelled`] when the
/// provider or a thread that never started dropped the reply unanswered.
pub(crate) fn once(answer: impl FnOnce(Result<Vec<Prediction>, Error>) + Send + 'static) -> Reply {
    let mut pending = Pending(Some(Box::new(answer)));
    Box::new(move |result| {
        if let Some(answer) = pending.0.take() {
            answer(result);
        }
    })
}

type Answer = Box<dyn FnOnce(Result<Vec<Prediction>, Error>) + Send>;

struct Pending(Option<Answer>);

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(answer) = self.0.take() {
            answer(Err(Error::Cancelled));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn asked(revision: u64) -> Asked {
        Asked {
            path: PathBuf::from("/p/a.rs"),
            revision: Revision::new(revision),
            selection: 3..3,
        }
    }

    #[test]
    fn only_the_answer_to_the_question_under_way_counts_and_only_once() {
        let mut questions = Questions::default();
        let first = questions.start(1, asked(4));
        let second = questions.start(2, asked(5));
        assert!(first.is_cancelled(), "a new question stops the old one");
        assert!(!second.is_cancelled());
        assert_eq!(questions.finish(1), None, "the old answer comes late");
        assert_eq!(questions.finish(2), Some(asked(5)));
        assert_eq!(questions.finish(2), None, "a question ends once");
        assert!(!questions.asking());
    }

    #[test]
    fn an_answer_after_an_abort_has_no_effect() {
        let mut questions = Questions::default();
        let cancel = questions.start(7, asked(1));
        assert!(questions.abort());
        assert!(cancel.is_cancelled());
        assert_eq!(questions.finish(7), None);
        assert!(!questions.abort(), "nothing left to stop");
    }

    type Seen = Arc<Mutex<Vec<Result<Vec<Prediction>, Error>>>>;

    fn recorded() -> (Seen, Reply) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let into = seen.clone();
        let reply = once(move |answer| into.lock().unwrap().push(answer));
        (seen, reply)
    }

    #[test]
    fn a_reply_ends_its_question_exactly_once_answered_or_dropped() {
        let (seen, reply) = recorded();
        reply(Ok(vec![]));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![Ok(vec![])],
            "no second end when the reply goes"
        );
        let (seen, reply) = recorded();
        drop(reply);
        assert_eq!(*seen.lock().unwrap(), vec![Err(Error::Cancelled)]);
    }
}
