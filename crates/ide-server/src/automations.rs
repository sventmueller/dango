//! Running the automations of `ide_automations` on a server (E592): one thread starts what is due and
//! looks after the agents that work on a prompt; each script runs on a thread of its own.

pub(crate) mod distant;
mod limited;
mod orders;
mod prompt;
mod script;

use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_agent_host::notify::Notice;
use ide_automations::wire::{AutomationList, Call, PromptAgent};
use ide_automations::words::why;
use ide_automations::{Automation, Book, Ending, Need, NotSet, Report, Run, Work, asking, report};
use ide_companion::AgentOffer;
use ide_connectors::rights::Marks as Whose;
use ide_core::explain::Explained;
use ide_server_cloud::catalogue;
use ide_wire::{Content, Refusal, refusal};
use splat_i18n::{t, tf};

use crate::automation_book::{Automations, RunId, now};
use crate::automation_rights::Own;
use crate::hub::Hub;
use crate::tabs::place::{self, Place};

/// Keeps the automations of `hub` in `file` and runs them from now on.
pub(crate) fn start(hub: &Arc<Hub>, file: PathBuf) {
    let automations = Arc::clone(hub.automations());
    let book = match Book::open_reporting(file.clone(), now(), |id, name| notify_disabled(hub, id, name)) {
        Ok(book) => book,
        Err(why) => {
            // Without its file the next change would replace what it holds.
            ide_core::diag::report("reading the automations", why);
            return;
        }
    };
    automations.state().book = book;
    let _ = automations.runs.set(file.with_file_name("automations"));
    let hub = Arc::downgrade(hub);
    let started = std::thread::Builder::new()
        .name("server-automations".into())
        .spawn(move || {
            while round(&hub, &automations) {
                automations.sleep();
            }
        });
    if let Err(why) = started {
        ide_core::diag::report("starting the automations", why);
    }
}

/// Starts what is due and takes in what ended; false once the server is gone.
fn round(hub: &Weak<Hub>, automations: &Automations) -> bool {
    let Some(hub) = hub.upgrade() else { return false };
    limited::remember(&hub);
    if automations.state().book.next().is_some_and(|due| due <= now()) {
        let _admitted = hub.enter();
        let now = now();
        let due = automations.state().book.take_due(now);
        for (automation, before) in due {
            begin(&hub, (automation, before), now, false);
        }
        let looks = automations.state().book.take_looks(now);
        for automation in looks {
            limited::look_soon(&hub, automation);
        }
        let beginnings = automations.state().book.take_beginnings(now);
        for automation in beginnings {
            limited::begin_soon(&hub, automation);
        }
    }
    prompt::look(&hub, automations);
    distant::look(&hub, automations);
    orders::look(&hub, automations);
    hub.central().stir();
    true
}

/// Keeps how `run` ended and tells the user of a finding, a failure and an automation switched off for failing too
/// often; a question and changes to accept are told where they come up.
fn end(hub: &Hub, run: &RunId, ending: Ending) {
    let automations = hub.automations();
    let name = automations.state().book.name(&run.automation);
    let told = match ending.need {
        Some(Need::Finding) => Some(match report(&ending.output) {
            Report::Finding(what) | Report::Failed(what) => what,
            Report::Nothing | Report::Missing => t("Der Lauf ist zu Ende, ohne ein Ergebnis zu melden.").to_owned(),
        }),
        Some(Need::Failure) => {
            let run = Run::started(run.started).ended(now(), ending.outcome, ending.output.clone());
            Some(tf("Fehlgeschlagen: {}", &[&why(&run).unwrap_or_default()]))
        }
        _ => None,
    };
    let gave_up = automations.end(run, ending);
    hub.central().stir();
    if let Some(name) = gave_up {
        notify_disabled(hub, &run.automation, &name);
    } else if let (Some(title), Some(body)) = (name, told) {
        hub.agents().post_notice(&Notice {
            key: format!("automation {}", run.automation),
            title,
            body,
        });
    }
}

fn notify_disabled(hub: &Hub, id: &str, name: &str) {
    hub.agents().post_notice(&Notice {
        key: format!("automation {id}"),
        title: tf("Automation „{}“ ausgeschaltet", &[name]),
        body: t("Sie ist mehrmals in Folge fehlgeschlagen.").to_owned(),
    });
}

/// Where `automation` runs, or why it does not.
fn place_of(hub: &Hub, automation: &Automation) -> Result<Place, Explained> {
    let gone = || Explained(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.").to_owned());
    let workspace = hub.tabs().find(&automation.workspace).ok_or_else(gone)?;
    let place = place::place_of(&workspace).map_err(|why: &str| Explained(why.to_owned()))?;
    if place.runs() {
        Ok(place)
    } else {
        Err(Explained(place::not_trusted().to_owned()))
    }
}

/// The work of a run on its thread, which tells the book how it ended.
type Running = Box<dyn FnOnce(&Arc<Hub>, &RunId) + Send>;

/// Starts the run, or the `trial`, of `automation` that the book has running since `started`, after the run `before`.
fn begin(hub: &Arc<Hub>, (automation, before): (Automation, Option<Run>), started: u64, trial: bool) {
    let run = RunId {
        automation: automation.id.clone(),
        started,
    };
    let place = match place_of(hub, &automation) {
        Ok(place) => place,
        Err(why) => return end(hub, &run, Ending::skipped(why.0)),
    };
    let most = automation.most_seconds();
    let work: Running = match automation.work {
        Work::Script { text, again_at_limit } => {
            let script = script::Script {
                name: automation.name.clone(),
                text,
                again_at_limit,
                folder: place.folder,
                longest: Duration::from_secs(most),
            };
            hub.automations().state().scripts.push(automation.name);
            Box::new(move |hub, run| script::run(hub, run, &script))
        }
        Work::Prompt {
            ref agent,
            ref text,
            ref mode,
        } => {
            let asked = prompt::Asked {
                agent: agent.clone(),
                mode: mode.clone(),
                prompt: asking(text),
                own: Own::of(&automation, &[], false),
                holds: Whose::default(),
                name: automation.name,
                until: started.saturating_add(most),
                after: None,
            };
            Box::new(move |hub, run| prompt::run(hub, run, (&place, asked), before))
        }
        work @ (Work::Order { .. } | Work::Issues { .. }) => {
            let title = automation.name;
            Box::new(move |hub, run| orders::run(hub, run, &place, title, work))
        }
        Work::Distant(work) => {
            let title = automation.name;
            Box::new(move |hub, run| distant::run(hub, run, title, work))
        }
        Work::Connected(_) | Work::Session(_) => {
            let how = if trial {
                limited::How::Trial
            } else {
                limited::How::Asked
            };
            Box::new(move |hub, run| limited::run(hub, run, (&place, &automation), (how, before)))
        }
        // The central workspace runs these itself.
        Work::Reminder { .. } | Work::Brief(_) | Work::Unknown => return end(hub, &run, Ending::skipped("")),
    };
    let (served, id) = (Arc::clone(hub), run.clone());
    let spawned = std::thread::Builder::new()
        .name("server-automation".into())
        .spawn(move || work(&served, &id));
    if let Err(why) = spawned {
        end(hub, &run, Ending::failed(why.to_string()));
    }
}

/// The automations as `by` may see them.
fn listed(hub: &Hub, by: By) -> AutomationList {
    let offset = ide_core::clock::local_tm(now()).map_or(0, |tm| tm.tm_gmtoff / 60);
    let agents = catalogue::offers(hub.agents(), hub.companion().agents()).into_iter();
    let mut listed = AutomationList {
        agents: agents
            .map(|AgentOffer { id, name }| PromptAgent {
                mode: crate::launching::mode_of(hub.work().tabs(), &id),
                id,
                name,
            })
            .collect(),
        orders: hub.factory().may_run(),
        sessions: true,
        ..(hub.automations().state().book).listed(i32::try_from(offset).unwrap_or_default())
    };
    limited::show(hub, &mut listed, by);
    listed
}

/// Who asks something of the automations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    /// An agent, after the user agreed to what its card said.
    Agent,
    Client {
        /// Whether it knows automations with services, so it does not lose what it cannot show.
        knows: bool,
        /// Whether it is the user's own app, whose word is the user's.
        proven: bool,
    },
}

/// Answers `call` of an agent or a client.
pub(crate) fn answer(hub: &Arc<Hub>, call: Call, by: By) -> Result<Content, Refusal> {
    let automations = hub.automations();
    if !automations.are_kept() {
        return Err(crate::calls::no_addon(ide_wire::capability::AUTOMATIONS));
    }
    let content = |answer: serde_json::Result<Content>| {
        answer.map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
    };
    limited::remember(hub);
    limited::may(hub, &call, by)?;
    let not_set = |why: NotSet| Refusal::coded(refusal::FAILED, why.words());
    let gone = || Refusal::coded(refusal::GONE, t("Diese Automation gibt es auf dem Server nicht mehr."));
    match call {
        Call::List {} => {}
        Call::Set { automation } => {
            if hub.tabs().find(&automation.workspace).is_none() {
                let why = t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.");
                return Err(Refusal::coded(refusal::GONE, why));
            }
            let kept = automation.clone();
            limited::forget_permits(hub, &kept.id, Some(&kept));
            let was_on = automations.state().book.get(&kept.id).is_some_and(|before| before.on);
            (automations.state().book.set(automation, now())).map_err(not_set)?;
            if kept.on && !was_on {
                limited::start_over(hub, &kept.id);
            }
            if matches!(by, By::Client { proven: true, .. }) {
                limited::agree(hub, &kept, None)?;
            }
            limited::keep(hub);
        }
        Call::Agree { id, mark } => {
            let kept = automations.state().book.get(&id).cloned().ok_or_else(gone)?;
            limited::agree(hub, &kept, Some(&mark))?;
        }
        Call::Remove { id } => {
            limited::forget_permits(hub, &id, None);
            automations.forget_inbox(&id);
            automations.state().book.remove(&id);
            limited::keep(hub);
        }
        Call::Switch { id, on } => {
            if on && automations.state().book.get(&id).is_some_and(|kept| !kept.on) {
                limited::start_over(hub, &id);
            }
            if !(automations.state().book.switch(&id, on, now())).map_err(not_set)? {
                return Err(gone());
            }
        }
        Call::Run { id, dry, .. } => {
            let now = now();
            let has_services = |kept: &Automation| kept.work.services().is_some();
            if dry && !automations.state().book.get(&id).is_some_and(has_services) {
                let why = t("Einen Probelauf gibt es nur mit verbundenen Diensten.");
                return Err(Refusal::coded(refusal::FAILED, why));
            }
            let begun = automations.state().book.begin(&id, now);
            let Some(begun) = begun else {
                let running = automations.state().book.last(&id).is_some_and(Run::is_running);
                let why = || Refusal::coded(refusal::RUNNING, t("Die Automation läuft gerade."));
                return Err(if running { why() } else { gone() });
            };
            if dry {
                automations.state().book.is_trial(&id, now);
            }
            begin(hub, begun, now, dry);
        }
        Call::Output { id, started } => {
            let state = automations.state();
            let run = match started {
                Some(started) => state.book.run(&id, started),
                None => state.book.last(&id),
            };
            return content(Content::of(run.ok_or_else(gone)?));
        }
        Call::Runs { id } => {
            let runs = automations.state().book.runs(&id);
            return content(Content::of(&runs.ok_or_else(gone)?));
        }
        Call::Pause { on } => automations.state().book.pause(on, now()),
        Call::Seen { id, started } => automations.state().book.wants(&id, started, None),
        Call::Project { workspace } => return content(Content::of(&orders::of_project(hub, &workspace)?)),
        Call::Release { workspace, url, hash } => {
            return content(Content::of(&orders::release(hub, &workspace, url, hash)?));
        }
        Call::Targets {} => return content(Content::of(&distant::targets(hub))),
    }
    automations.changed.notify_all();
    content(Content::of(&listed(hub, by)))
}

#[cfg(test)]
mod tests;
