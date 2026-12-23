//! The answer an effect owes its order (E508): the order waits for it, so work that is lost on the way, as when a lane
//! takes no more, a thread does not start or the work panics, answers that it did not run.

use ide_factory::{InputKind, OperationId, OrderId};

use super::delivery::Delivery;
use super::not_run::NotRun;
use super::{Back, git};

type Lost = Box<dyn FnOnce(NotRun) -> Delivery + Send>;

/// An answer still to give; dropped without one, it gives what its order hears of lost work.
pub(super) struct Owed {
    deliver: Box<dyn Fn(Delivery) + Send>,
    lost: Option<Lost>,
}

impl Owed {
    /// An answer owed through `back`; `lost` makes it of the reason when the work is lost.
    pub(super) fn new(back: Back, lost: impl FnOnce(NotRun) -> Delivery + Send + 'static) -> Owed {
        Owed::through(move |delivery| back.deliver(delivery), lost)
    }

    fn through(
        deliver: impl Fn(Delivery) + Send + 'static,
        lost: impl FnOnce(NotRun) -> Delivery + Send + 'static,
    ) -> Owed {
        Owed {
            deliver: Box::new(deliver),
            lost: Some(Box::new(lost)),
        }
    }

    pub(super) fn answer(mut self, delivery: Delivery) {
        self.lost = None;
        (self.deliver)(delivery);
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        if let Some(lost) = self.lost.take() {
            ide_core::diag::report("an order's step", "it was lost before it answered");
            (self.deliver)(lost(NotRun::Lost));
        }
    }
}

/// What the order hears of its operation `op` when the work for it is lost.
pub(super) fn lost(order: &OrderId, op: &OperationId) -> impl FnOnce(NotRun) -> InputKind + Send + 'static {
    let (order, op) = (order.clone(), op.clone());
    move |why| InputKind::Done {
        order,
        op,
        result: git::failed(&why),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, channel};

    use ide_factory::checks::Cause;
    use ide_factory::{InputKind, OrderId};

    use super::*;

    /// An answer owed for a diff, and what its order hears.
    fn owed() -> (Owed, Receiver<Delivery>) {
        let (sent, heard) = channel();
        let owed = Owed::through(
            move |delivery| sent.send(delivery).unwrap(),
            |why| diff(Err(why.into())),
        );
        (owed, heard)
    }

    fn diff(files: Result<Vec<ide_factory::relevance::Change>, Cause>) -> Delivery {
        let input = InputKind::Diff(OrderId("o-1".into()), ide_factory::RunId(1), files);
        Delivery::Input(PathBuf::from("/w"), Box::new(input))
    }

    /// The reasons of the failed answers heard, `None` for one that did not fail.
    fn reasons(heard: &Receiver<Delivery>) -> Vec<Option<Cause>> {
        heard
            .try_iter()
            .map(|delivery| match delivery {
                Delivery::Input(_, input) => match *input {
                    InputKind::Diff(.., files) => files.err(),
                    _ => panic!("another input"),
                },
                _ => panic!("another delivery"),
            })
            .collect()
    }

    #[test]
    fn work_that_answers_is_heard_once() {
        let (owed, heard) = owed();
        owed.answer(diff(Ok(Vec::new())));
        assert_eq!(reasons(&heard), [None]);
    }

    #[test]
    fn work_nobody_took_answers_that_it_did_not_run() {
        let (owed, heard) = owed();
        let refused = move || owed.answer(diff(Ok(Vec::new())));
        drop(refused);
        assert_eq!(reasons(&heard), [Some(NotRun::Lost.into())]);
    }

    #[test]
    fn work_that_panics_answers_that_it_did_not_run() {
        let (owed, heard) = owed();
        let ran = std::thread::spawn(move || {
            let _owed = owed;
            panic!("in the work");
        });
        assert!(ran.join().is_err());
        assert_eq!(reasons(&heard), [Some(NotRun::Lost.into())]);
    }
}
