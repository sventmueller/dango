//! An answer someone waits for, given in every case: work that is lost on the way, as when a lane takes no more or a
//! call panics, answers what it was made with.

pub(super) struct Reply<T> {
    done: Option<Box<dyn FnOnce(T) + Send>>,
    lost: Option<T>,
}

impl<T> Reply<T> {
    /// An answer for `done`, which hears `lost` when nobody gives one.
    pub(super) fn new(done: Box<dyn FnOnce(T) + Send>, lost: T) -> Reply<T> {
        Reply {
            done: Some(done),
            lost: Some(lost),
        }
    }

    pub(super) fn give(mut self, answer: T) {
        if let Some(done) = self.done.take() {
            done(answer);
        }
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        if let (Some(done), Some(lost)) = (self.done.take(), self.lost.take()) {
            done(lost);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn a_lost_answer_is_given_and_a_given_one_comes_once() {
        let (sent, heard) = channel();
        let other = sent.clone();
        Reply::new(Box::new(move |n| sent.send(n).unwrap()), 0).give(7);
        drop(Reply::new(Box::new(move |n| other.send(n).unwrap()), 1));
        assert_eq!(heard.try_iter().collect::<Vec<i32>>(), [7, 1]);
    }
}
