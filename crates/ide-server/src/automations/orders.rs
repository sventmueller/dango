//! Automations whose work the Software Factory does (E598, E601): the orders a run makes, what became of them, and the
//! issues of the project that wait for a maintainer's release (E600).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ide_automations::wire::{ProjectOrders, Recurring, WaitingIssue};
use ide_automations::{Ending, MOST_ISSUES, Need, Outcome, Run, RunOrder, Work};
use ide_factory::OrderId;
use ide_factory::options::Flow;
use ide_leitstand::model::words;
use ide_leitstand::wire::{
    AutomationWork, Call, Made, NoOrder, OrderStanding, OrderState, RecurringLine, ReleaseOutcome, WaitingIssues,
};
use ide_thread::ThreadId;
use ide_wire::{Refusal, refusal};
use splat_i18n::t;

use super::distant;
use crate::automation_book::{Automations, RunId};
use crate::hub::Hub;
use crate::tabs::place::{self, Place};

/// How long making orders may take, which reads the issues of the project and who released them.
const MAKING: Duration = Duration::from_secs(5 * 60);
/// How long a question to the factory may take that asks the project's host.
const ASKING: Duration = Duration::from_secs(60);
/// How long a question to the factory may take that it answers by itself.
const LOOKING: Duration = Duration::from_secs(5);
/// How long a run waits for a factory that still starts, as after a restart of the machine.
const STARTING: Duration = Duration::from_secs(60);
/// How often the orders of the runs are looked at.
const AGAIN: Duration = Duration::from_secs(10);

fn factory_work(title: String, work: Work) -> Option<AutomationWork> {
    match work {
        Work::Order { text, criteria, full } => Some(AutomationWork::Order {
            title,
            goal: text,
            flow: if full { Flow::Planned } else { Flow::Single },
            criteria: (criteria.lines().map(str::trim))
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect(),
        }),
        Work::Issues { most } => Some(AutomationWork::Issues {
            most: most.clamp(1, MOST_ISSUES),
        }),
        Work::Script { .. }
        | Work::Prompt { .. }
        | Work::Connected(_)
        | Work::Session(_)
        | Work::Distant(_)
        | Work::Reminder { .. }
        | Work::Brief(_)
        | Work::Unknown => None,
    }
}

/// Has the factory make the orders of `work`; [`look`] follows them from then on.
pub(super) fn run(hub: &Hub, run: &RunId, place: &Place, title: String, work: Work) {
    let Some(work) = factory_work(title, work) else {
        return super::end(hub, run, Ending::skipped(""));
    };
    let call = || Call::AutomationWork {
        root: place.folder.clone(),
        automation: run.automation.clone(),
        work: work.clone(),
        once: ThreadId::new().to_string(),
    };
    let none = || Made::Nothing {
        why: NoOrder::NoFactory,
    };
    let until = Instant::now() + STARTING;
    let made = loop {
        let starts = hub.factory().may_run() && !hub.factory().is_installed();
        let made = if starts {
            none()
        } else {
            hub.factory().ask(call(), MAKING).unwrap_or_else(none)
        };
        // One that just began may still read its logs.
        if made != none() || !hub.factory().may_run() || Instant::now() >= until {
            break made;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    match made {
        Made::Orders { orders } => {
            let orders = orders.into_iter().map(|made| RunOrder {
                id: made.id.0,
                title: made.title,
                server: None,
            });
            let automations = hub.automations();
            (automations.state().book).made(&run.automation, run.started, orders.collect());
            automations.changed.notify_all();
        }
        Made::Nothing { why } => super::end(hub, run, without_order(&why)),
    }
}

fn without_order(why: &NoOrder) -> Ending {
    let said = words::no_order(why);
    match why {
        NoOrder::NothingReleased => Ending::done(said),
        NoOrder::StillOpen { .. } => Ending::held(said),
        NoOrder::NoFactory | NoOrder::Refused { .. } => Ending::skipped(said),
        NoOrder::Failed { .. } => Ending::failed(said),
    }
}

/// What a look at the orders of a run comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Look {
    /// They are at work, one of them with a question or not.
    Goes(Option<Need>),
    Ends(Ending),
    /// The run ended before, and nothing of it waits for the user any more.
    Settled(Option<String>),
}

fn line(state: &OrderState) -> String {
    format!("{}: {}", state.title, state.reason)
}

/// Where `run` stands with its orders in `states`; an order that is gone from there was deleted by the user.
fn stands(run: &Run, states: &[OrderState]) -> Look {
    let any = |standing| states.iter().any(|state| state.standing == standing);
    let works = any(OrderStanding::Working) || any(OrderStanding::Question);
    let failed = any(OrderStanding::Failed);
    let summary = || {
        let mut lines: Vec<_> = states.iter().collect();
        lines.sort_by_key(|state| state.standing == OrderStanding::Failed);
        lines.into_iter().map(line).collect::<Vec<_>>().join("\n")
    };
    if !run.is_running() {
        return if works || any(OrderStanding::Acceptance) {
            Look::Goes(Some(Need::Acceptance))
        } else {
            Look::Settled(failed.then(summary))
        };
    }
    if any(OrderStanding::Question) {
        return Look::Goes(Some(Need::Question));
    }
    if works {
        return Look::Goes(None);
    }
    let said = summary();
    Look::Ends(if any(OrderStanding::Acceptance) {
        Ending {
            outcome: if failed { Outcome::Failed } else { Outcome::Done },
            output: said,
            need: Some(Need::Acceptance),
        }
    } else if failed {
        Ending::failed(said)
    } else if said.is_empty() {
        Ending::done(t("Den Auftrag gibt es nicht mehr."))
    } else {
        Ending::done(said)
    })
}

/// Tells the book how the orders of its runs stand.
pub(super) fn look(hub: &Hub, automations: &Automations) {
    let open = {
        let mut state = automations.state();
        if state.orders_due.is_some_and(|due| Instant::now() < due) {
            return;
        }
        state.orders_due = Some(Instant::now() + AGAIN);
        state.book.with_orders()
    };
    let open = open.into_iter().filter(|(_, _, run)| !distant::is_distant(run));
    for (automation, workspace, run) in open {
        let Some(root) = hub.tabs().find(&workspace).map(|workspace| workspace.folder) else {
            continue;
        };
        let orders = run.orders.iter().map(|order| OrderId(order.id.clone())).collect();
        // Without an answer the factory does not run for the folder now, so its orders rest.
        let states: Option<Option<Vec<OrderState>>> = hub.factory().ask(Call::OrderStates { root, orders }, LOOKING);
        let Some(states) = states.flatten() else { continue };
        let id = RunId {
            automation,
            started: run.started,
        };
        match stands(&run, &states) {
            Look::Goes(need) => (automations.state().book).wants(&id.automation, id.started, need),
            Look::Settled(failure) => {
                let disabled = automations
                    .state()
                    .book
                    .settle_orders(&id.automation, id.started, failure);
                if disabled {
                    let name = automations.state().book.name(&id.automation);
                    if let Some(name) = name {
                        super::notify_disabled(hub, &id.automation, &name);
                    }
                }
            }
            Look::Ends(ending) => super::end(hub, &id, ending),
        }
    }
}

/// The folder of the server's workspace `workspace`, where its project may do something.
fn folder(hub: &Hub, workspace: &str) -> Result<PathBuf, Refusal> {
    let gone = || {
        let why = t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.");
        Refusal::coded(refusal::GONE, why)
    };
    let workspace = hub.tabs().find(workspace).ok_or_else(gone)?;
    let place = place::place_of(&workspace).map_err(|why: &str| Refusal::coded(refusal::FAILED, why))?;
    if place.runs() {
        Ok(place.folder)
    } else {
        Err(Refusal::coded(refusal::FAILED, place::not_trusted()))
    }
}

/// What the project of `workspace` has beside its automations.
pub(super) fn of_project(hub: &Hub, workspace: &str) -> Result<ProjectOrders, Refusal> {
    let root = folder(hub, workspace)?;
    let recurring: Vec<RecurringLine> = (hub.factory().ask(Call::Recurring(root.clone()), LOOKING)).unwrap_or_default();
    // A project that takes no issues neither asks its host nor counts every open issue as waiting.
    let all = hub.automations().state().book.takes_issues(workspace);
    let waiting: WaitingIssues = (hub.factory().ask(Call::WaitingIssues { root, all }, ASKING)).unwrap_or_default();
    Ok(ProjectOrders {
        recurring: (recurring.into_iter())
            .map(|line| Recurring {
                title: line.title,
                when: if line.on {
                    words::interval(line.interval)
                } else {
                    t("Noch nicht bestätigt").to_owned()
                },
            })
            .collect(),
        issues: (waiting.issues.into_iter())
            .map(|issue| WaitingIssue {
                number: issue.number,
                title: issue.title,
                url: issue.url,
                author: issue.author,
                body: issue.body,
                hash: issue.hash,
                why: Some(words::not_released(issue.why).to_owned()),
            })
            .collect(),
        problem: Some(waiting.failure).filter(|failure| !failure.is_empty()),
    })
}

/// Releases the issue at `url` as the user read it, whose text has the hash `hash`; what waits then.
pub(super) fn release(hub: &Hub, workspace: &str, url: String, hash: String) -> Result<ProjectOrders, Refusal> {
    let root = folder(hub, workspace)?;
    let once = ThreadId::new().to_string();
    let call = Call::ReleaseIssue { root, url, hash, once };
    let refused = |why: String| Err(Refusal::coded(refusal::FAILED, why));
    match hub.factory().ask(call, ASKING) {
        Some(ReleaseOutcome::Released { .. }) => of_project(hub, workspace),
        Some(ReleaseOutcome::Refused { why }) => refused(words::release_refusal(&why)),
        None => refused(words::no_order(&NoOrder::NoFactory)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(need: Option<Need>, running: bool) -> Run {
        let begun = Run {
            need,
            orders: vec![RunOrder {
                id: "o-1".into(),
                title: "Tidy".into(),
                server: None,
            }],
            ..Run::started(1)
        };
        if running {
            begun
        } else {
            begun.ended(2, Outcome::Done, String::new())
        }
    }

    fn at(standings: &[OrderStanding]) -> Vec<OrderState> {
        let state = |standing: &OrderStanding| OrderState {
            id: OrderId("o-1".into()),
            title: "Tidy".into(),
            standing: *standing,
            reason: "so".into(),
        };
        standings.iter().map(state).collect()
    }

    #[test]
    fn a_run_goes_on_until_none_of_its_orders_works() {
        use OrderStanding::{Aborted, Acceptance, Done, Failed, Question, Working};
        let look = |standings: &[OrderStanding]| stands(&run(None, true), &at(standings));
        assert_eq!(look(&[Working, Acceptance]), Look::Goes(None));
        assert_eq!(look(&[Working, Question]), Look::Goes(Some(Need::Question)));
        let ends = |standings: &[OrderStanding]| match look(standings) {
            Look::Ends(ending) => (ending.outcome, ending.need),
            other => panic!("{other:?}"),
        };
        assert_eq!(ends(&[Acceptance, Failed]), (Outcome::Failed, Some(Need::Acceptance)));
        assert_eq!(ends(&[Done, Failed]), (Outcome::Failed, Some(Need::Failure)));
        assert_eq!(ends(&[Done, Aborted]), (Outcome::Done, None));
        assert_eq!(ends(&[]), (Outcome::Done, None), "the user deleted it");
    }

    #[test]
    fn changes_wait_for_the_user_until_they_are_accepted_or_dropped() {
        let waits = run(Some(Need::Acceptance), false);
        for goes in [OrderStanding::Acceptance, OrderStanding::Working] {
            assert_eq!(stands(&waits, &at(&[goes])), Look::Goes(Some(Need::Acceptance)));
        }
        assert!(matches!(
            stands(&waits, &at(&[OrderStanding::Done, OrderStanding::Failed])),
            Look::Settled(Some(_))
        ));
        for settled in [OrderStanding::Done, OrderStanding::Aborted] {
            assert_eq!(stands(&waits, &at(&[settled])), Look::Settled(None));
        }
    }

    #[test]
    fn an_order_takes_its_criteria_line_by_line() {
        let work = |full| Work::Order {
            text: "Tidy up".into(),
            criteria: " builds \n\nno warnings".into(),
            full,
        };
        let Some(AutomationWork::Order { flow, criteria, .. }) = factory_work("Tidy".into(), work(false)) else {
            panic!("an order");
        };
        assert_eq!((flow, criteria.len()), (Flow::Single, 2));
        let planned = factory_work("Tidy".into(), work(true));
        assert!(matches!(
            planned,
            Some(AutomationWork::Order {
                flow: Flow::Planned,
                ..
            })
        ));
    }
}
