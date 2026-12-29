//! Several requests for one answer: the last that is answered hands all answers on.

use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;

type Done<T> = Box<dyn FnOnce(Vec<T>) + Send>;

/// Hands the answers of several requests on together, once the last is there.
pub struct Gather<T>(Arc<Mutex<Gathering<T>>>);

struct Gathering<T> {
    waiting: usize,
    answers: Vec<T>,
    done: Option<Done<T>>,
}

impl<T> Clone for Gather<T> {
    fn clone(&self) -> Gather<T> {
        Gather(self.0.clone())
    }
}

impl<T> Gather<T> {
    /// Hands the answers of `waiting` requests to `done` on the thread of the last, at once where there are none.
    pub fn new(waiting: usize, done: impl FnOnce(Vec<T>) + Send + 'static) -> Gather<T> {
        let gather = Gather(Arc::new(Mutex::new(Gathering {
            waiting,
            answers: Vec::with_capacity(waiting),
            done: Some(Box::new(done)),
        })));
        gather.hand_on();
        gather
    }

    /// One request was answered with `answer`.
    pub fn add(&self, answer: T) {
        {
            let mut gathering = self.0.lock_repairing("the answers to an agent's request", |_| {});
            gathering.answers.push(answer);
            gathering.waiting = gathering.waiting.saturating_sub(1);
        }
        self.hand_on();
    }

    fn hand_on(&self) {
        let last = {
            let mut gathering = self.0.lock_repairing("the answers to an agent's request", |_| {});
            if gathering.waiting > 0 {
                return;
            }
            let answers = std::mem::take(&mut gathering.answers);
            gathering.done.take().map(|done| (done, answers))
        };
        if let Some((done, answers)) = last {
            done(answers);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_answer_hands_all_on_and_no_request_hands_on_nothing_at_once() {
        let (sender, heard) = std::sync::mpsc::channel();
        let none = sender.clone();
        Gather::<u8>::new(0, move |answers| none.send(answers).unwrap());
        assert_eq!(heard.try_recv().unwrap(), Vec::<u8>::new());
        let gather = Gather::new(2, move |answers| sender.send(answers).unwrap());
        gather.add(1);
        assert!(heard.try_recv().is_err());
        gather.clone().add(2);
        assert_eq!(heard.try_recv().unwrap(), [1, 2]);
        gather.add(3);
        assert!(heard.try_recv().is_err(), "it hands on once");
    }
}
