//! What the Leitstand learned from one folder's orders (B47): their figures, when its recurring orders last came, and what a
//! step's log says ended.

use ide_factory::event::Event;
use ide_factory::log::LogEntry;
use ide_factory::metrics::Metrics;
use ide_factory::workflow::recurring::{RecurringOrder, Schedule};
use ide_factory::{Condition, OrderId, Refusal, Station, WaitReason};

/// When each recurring order of a folder last came.
#[derive(Debug)]
pub(super) enum Dates {
    Known(Schedule),
    /// The disk did not give them, so nobody knows which are due, and none comes until the next start.
    Unknown,
}

impl Dates {
    /// The orders of `list` due at wall-clock `now`; `None` where nothing is to be created or kept.
    pub(super) fn due(
        &mut self,
        list: &[RecurringOrder],
        now: u64,
        open: impl Fn(&OrderId) -> bool,
    ) -> Option<Vec<RecurringOrder>> {
        let Dates::Known(schedule) = self else { return None };
        // The list is empty also before the workflow file was read; the dates forgotten then would make every order due.
        if list.is_empty() {
            return None;
        }
        let before = schedule.clone();
        let due: Vec<RecurringOrder> = schedule.due(list, now, open).into_iter().cloned().collect();
        (!due.is_empty() || *schedule != before).then_some(due)
    }
}

/// What the Leitstand learned from one folder's orders.
pub(super) struct Learned {
    /// The figures as last computed; none before the first time.
    pub(super) metrics: Option<Metrics>,
    pub(super) dates: Dates,
    /// The last rule proposal asked for, which may not have reached the factory yet.
    pub(super) proposed: Option<OrderId>,
}

impl Learned {
    pub(super) fn new(dates: Dates) -> Learned {
        Learned {
            metrics: None,
            dates,
            proposed: None,
        }
    }

    /// Lets the next finding propose again when `refused` names the last proposal, which never becomes an order.
    pub(super) fn forget_refused(&mut self, refused: &[Refusal]) {
        if self.proposed.is_some() && refused.iter().any(|refusal| refusal.order == self.proposed) {
            self.proposed = None;
        }
    }
}

/// What the log of one step says ended.
#[derive(Default)]
pub(super) struct Ended {
    /// An order reached its acceptance, ended or failed, so the figures change.
    pub(super) figures: bool,
    /// The orders that failed or ended escalated.
    pub(super) escalated: Vec<OrderId>,
}

pub(super) fn ended(log: &[LogEntry]) -> Ended {
    let mut ended = Ended::default();
    for entry in log {
        match &entry.event {
            Event::Entered {
                station: Station::Acceptance | Station::Done,
            }
            | Event::Condition {
                condition: Condition::Aborted,
            } => ended.figures = true,
            Event::Condition {
                condition:
                    Condition::Failed(_) | Condition::Waiting(WaitReason::ReviewRoundsSpent | WaitReason::Unclear),
            } => {
                ended.figures = true;
                if !ended.escalated.contains(&entry.order) {
                    ended.escalated.push(entry.order.clone());
                }
            }
            _ => {}
        }
    }
    ended
}

#[cfg(test)]
mod tests {
    use ide_factory::workflow::recurring::Interval;

    use super::*;

    const NOW: u64 = 1_700_000_000_000;

    fn list() -> [RecurringOrder; 1] {
        [RecurringOrder::new(
            "Dead code",
            "Remove it.",
            &["it builds"],
            Interval::Daily,
        )]
    }

    #[test]
    fn dates_nobody_knows_make_no_order_due_and_are_not_kept() {
        assert_eq!(Dates::Unknown.due(&list(), NOW, |_| false), None);
    }

    #[test]
    fn only_the_refusal_of_the_proposal_itself_forgets_it() {
        let refusal = |order: &str| Refusal {
            order: Some(OrderId(order.into())),
            why: ide_factory::Refused::NotNow,
        };
        let mut learned = Learned::new(Dates::Unknown);
        learned.proposed = Some(OrderId("o-2".into()));
        learned.forget_refused(&[refusal("o-1")]);
        assert_eq!(learned.proposed, Some(OrderId("o-2".into())));
        learned.forget_refused(&[refusal("o-1"), refusal("o-2")]);
        assert_eq!(learned.proposed, None);
    }

    #[test]
    fn a_workflow_file_not_read_yet_forgets_no_dates() {
        let mut dates = Dates::Known(Schedule::default());
        assert_eq!(dates.due(&list(), NOW, |_| false).map(|due| due.len()), Some(1));
        assert_eq!(dates.due(&[], NOW, |_| false), None);
        assert_eq!(dates.due(&list(), NOW + 1, |_| false), None, "it came already");
    }
}
