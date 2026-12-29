//! Automations whose order another server carries out (E645): it asks its user there or was allowed to do without, and
//! only the id and how the order stands come back. While nobody knows how the last one stands, no further one goes out.

use ide_automations::wire::{Target, Targets};
use ide_automations::{Distant, Ending, Need, Run, RunOrder};
use ide_peering::sent::{Entry, State};
use ide_peering::wire::{Errand, Stage, TOO_MUCH};
use splat_i18n::{t, tf};

use crate::automation_book::{Automations, RunId};
use crate::hub::Hub;
use crate::linked::give::{self, Giver, NotGiven};

pub(super) fn is_distant(run: &Run) -> bool {
    run.orders.iter().any(|order| order.server.is_some())
}

/// Has the other server make the order of `work`; [`look`] follows it from then on.
pub(crate) fn run(hub: &Hub, run: &RunId, title: String, work: Distant) {
    if let Some(last) = give::last_of(hub, &run.automation).filter(|last| !last.state.is_over()) {
        let why = if last.state == State::Unclear {
            tf(
                "Ob der letzte Auftrag bei {} angekommen ist, ist noch ungeklärt.",
                &[&work.server_name],
            )
        } else {
            tf("Der letzte Auftrag bei {} ist noch offen.", &[&work.server_name])
        };
        return super::end(hub, run, Ending::held(why));
    }
    let by = Giver {
        key: &run.automation,
        name: &title,
        is_automation: true,
    };
    let errand = Errand::Order {
        project: work.project,
        title: title.clone(),
        text: work.text,
    };
    match give::work(hub, &work.server, by, errand) {
        Ok(given) => {
            let order = RunOrder {
                id: given.id,
                title,
                server: Some(work.server_name),
            };
            let automations = hub.automations();
            (automations.state().book).made(&run.automation, run.started, vec![order]);
            automations.changed.notify_all();
        }
        Err(why) => super::end(hub, run, without_order(&why)),
    }
}

fn without_order(why: &NotGiven) -> Ending {
    match why {
        // Neither is wrong with the automation: the other wakes up, and a new day begins.
        NotGiven::Away(_) => Ending::held(why.to_string()),
        NotGiven::Refused { why: refused, .. } if refused.is(TOO_MUCH) => Ending::held(why.to_string()),
        _ => Ending::skipped(why.to_string()),
    }
}

/// How the run with the order `given` at `server` stands: what it wants of the user meanwhile, or how it ended.
fn stands(state: State, server: &str) -> Result<Option<Need>, Ending> {
    let stage = match state {
        State::Unclear => return Ok(Some(Need::Unclear)),
        State::NotSent => return Err(Ending::skipped(tf("Der Auftrag kam bei {} nie an.", &[server]))),
        State::Taken(stage) => stage,
    };
    Err(match stage {
        Stage::Running | Stage::Unknown => return Ok(None),
        Stage::Asked | Stage::Waiting => return Ok(Some(Need::Question)),
        Stage::Done => Ending::done(tf("Auf {} fertig.", &[server])),
        Stage::Failed => Ending::failed(tf("Auf {} fehlgeschlagen.", &[server])),
        Stage::Refused => Ending::held(tf("Auf {} abgelehnt.", &[server])),
        Stage::Stopped => Ending::held(tf("Auf {} abgebrochen.", &[server])),
        Stage::Lapsed => Ending::held(tf("Auf {} hat niemand den Auftrag erlaubt.", &[server])),
        Stage::Missing => Ending::skipped(tf("Der Auftrag kam bei {} nie an.", &[server])),
    })
}

/// Tells the book how the orders of its runs stand at the other servers, as those said last.
pub(crate) fn look(hub: &Hub, automations: &Automations) {
    let open = automations.state().book.with_orders();
    for (automation, _, run) in open.into_iter().filter(|(_, _, run)| is_distant(run)) {
        let Some((id, server)) = run.orders.first().map(|order| (&order.id, order.server.as_deref())) else {
            continue;
        };
        let given: Option<Entry> = hub.links().sent().and_then(|sent| sent.get(id).cloned());
        let server = server.unwrap_or_default();
        let stood = match given {
            Some(given) => stands(given.state, server),
            None => Err(Ending::held(t("Den Auftrag gibt es nicht mehr."))),
        };
        let id = RunId {
            automation,
            started: run.started,
        };
        match stood {
            Ok(need) => (automations.state().book).wants(&id.automation, id.started, need),
            Err(ending) => super::end(hub, &id, ending),
        }
    }
}

/// The projects of the reachable other servers that take orders from this one.
pub(crate) fn targets(hub: &Hub) -> Targets {
    let others = give::others(hub);
    let asked: Vec<_> = std::thread::scope(|scope| {
        let asked: Vec<_> = (others.iter())
            .map(|other| scope.spawn(move || other.is_connected.then(|| give::offers(hub, &other.id))))
            .collect();
        asked.into_iter().map(|asked| asked.join().ok().flatten()).collect()
    });
    let mut targets = Targets::default();
    for (other, offers) in others.into_iter().zip(asked) {
        let Some(Ok(offers)) = offers else {
            targets.away.push(other.name);
            continue;
        };
        let offered = offers.projects.into_iter().filter(|offer| offer.orders);
        targets.targets.extend(offered.map(|offer| Target {
            server: other.id.clone(),
            server_name: other.name.clone(),
            project: offer.project,
            project_name: offer.name,
            unasked: offer.unasked,
        }));
    }
    targets
}

#[cfg(test)]
mod tests {
    use ide_automations::Outcome;
    use ide_wire::Refusal;

    use super::*;

    #[test]
    fn a_run_goes_on_for_as_long_as_more_may_come_of_its_order() {
        assert_eq!(stands(State::Unclear, "evo"), Ok(Some(Need::Unclear)));
        assert_eq!(stands(State::Taken(Stage::Running), "evo"), Ok(None));
        assert_eq!(stands(State::Taken(Stage::Asked), "evo"), Ok(Some(Need::Question)));
        let ends = |state| stands(state, "evo").map_err(|ending| (ending.outcome, ending.need));
        assert_eq!(ends(State::Taken(Stage::Done)), Err((Outcome::Done, None)));
        assert_eq!(
            ends(State::Taken(Stage::Failed)),
            Err((Outcome::Failed, Some(Need::Failure)))
        );
        assert_eq!(ends(State::Taken(Stage::Refused)), Err((Outcome::Skipped, None)));
        assert_eq!(ends(State::NotSent), Err((Outcome::Skipped, Some(Need::Failure))));
    }

    #[test]
    fn a_sleeping_server_and_a_full_day_are_no_failures_of_the_automation() {
        let refused = |code| NotGiven::Refused {
            server: "evo".into(),
            why: Refusal::coded(code, "why"),
        };
        let away = without_order(&NotGiven::Away("evo".into()));
        assert_eq!((away.outcome, away.need), (Outcome::Skipped, None));
        assert!(away.output.contains("evo"));
        assert_eq!(without_order(&refused(TOO_MUCH)).need, None);
        assert_eq!(
            without_order(&refused(ide_peering::wire::NOT_ALLOWED)).need,
            Some(Need::Failure)
        );
    }
}
