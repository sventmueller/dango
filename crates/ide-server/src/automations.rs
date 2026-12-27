//! Running the automations of `ide_automations` on a server without a Mac (E574): one thread starts what is due and
//! looks after the agents that work on a prompt; each script runs on a thread of its own.

mod prompt;
mod script;

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use ide_automations::wire::{AutomationList, Call, PromptAgent};
use ide_automations::{Automation, Book, Outcome, Run, Work};
use ide_companion::AgentOffer;
use ide_core::explain::Explained;
use ide_server_cloud::catalogue;
use ide_wire::{Content, Refusal, refusal};
use splat_i18n::t;

use crate::automation_book::{Automations, RunId, now};
use crate::hub::Hub;
use crate::tabs::place::{self, Place};

/// Keeps the automations of `hub` in `file` and runs them from now on.
pub(crate) fn start(hub: &Arc<Hub>, file: PathBuf) {
    let automations = Arc::clone(hub.automations());
    let book = match Book::open(file.clone(), now()) {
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
    if automations.state().book.next().is_some_and(|due| due <= now()) {
        let _admitted = hub.enter();
        let now = now();
        let due = automations.state().book.take_due(now);
        for (automation, before) in due {
            begin(&hub, automation, before, now);
        }
    }
    prompt::look(&hub, automations);
    true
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
type Running = Box<dyn FnOnce(&Hub, &RunId) + Send>;

/// Starts the run of `automation` that the book has running since `started`, after the run `before`.
fn begin(hub: &Arc<Hub>, automation: Automation, before: Option<Run>, started: u64) {
    let run = RunId {
        automation: automation.id.clone(),
        started,
    };
    let place = match place_of(hub, &automation) {
        Ok(place) => place,
        Err(why) => return hub.automations().end(&run, Outcome::Skipped, &why.0),
    };
    let work: Running = match automation.work {
        Work::Script { text, again_at_limit } => {
            let script = script::Script {
                name: automation.name.clone(),
                text,
                again_at_limit,
                folder: place.folder,
            };
            hub.automations().state().scripts.push(automation.name);
            Box::new(move |hub, run| script::run(hub, run, &script))
        }
        Work::Prompt { agent, text, mode } => {
            let asked = prompt::Asked {
                name: automation.name,
                agent,
                text,
                mode,
            };
            Box::new(move |hub, run| prompt::run(hub, run, (&place, asked), before))
        }
        Work::Unknown => return hub.automations().end(&run, Outcome::Skipped, ""),
    };
    let (served, id) = (Arc::clone(hub), run.clone());
    let spawned = std::thread::Builder::new()
        .name("server-automation".into())
        .spawn(move || work(&served, &id));
    if let Err(why) = spawned {
        hub.automations().end(&run, Outcome::Failed, &why.to_string());
    }
}

fn listed(hub: &Hub) -> AutomationList {
    let offset = ide_core::clock::local_tm(now()).map_or(0, |tm| tm.tm_gmtoff / 60);
    let agents = catalogue::offers(hub.agents(), hub.companion().agents()).into_iter();
    AutomationList {
        agents: agents.map(|AgentOffer { id, name }| PromptAgent { id, name }).collect(),
        ..(hub.automations().state().book).listed(i32::try_from(offset).unwrap_or_default())
    }
}

/// Answers a client's `call`.
pub(crate) fn answer(hub: &Arc<Hub>, call: Call) -> Result<Content, Refusal> {
    let automations = hub.automations();
    if !automations.are_kept() {
        return Err(crate::calls::no_addon(ide_wire::capability::AUTOMATIONS));
    }
    let content = |answer: serde_json::Result<Content>| {
        answer.map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
    };
    let gone = || Refusal::coded(refusal::GONE, t("Diese Automation gibt es auf dem Server nicht mehr."));
    match call {
        Call::List {} => {}
        Call::Set { automation } => {
            if hub.tabs().find(&automation.workspace).is_none() {
                let why = t("Der Arbeitsbereich ist auf dem Server nicht mehr offen.");
                return Err(Refusal::coded(refusal::GONE, why));
            }
            (automations.state().book.set(automation, now()))
                .map_err(|why| Refusal::coded(refusal::FAILED, why.words()))?;
        }
        Call::Remove { id } => automations.state().book.remove(&id),
        Call::Switch { id, on } => {
            if !automations.state().book.switch(&id, on, now()) {
                return Err(gone());
            }
        }
        Call::Run { id, .. } => {
            let now = now();
            let begun = automations.state().book.begin(&id, now);
            let Some((automation, before)) = begun else {
                let running = automations.state().book.last(&id).is_some_and(Run::is_running);
                let why = || Refusal::coded(refusal::RUNNING, t("Die Automation läuft gerade."));
                return Err(if running { why() } else { gone() });
            };
            begin(hub, automation, before, now);
        }
        Call::Output { id } => {
            let last = automations.state().book.last(&id).cloned();
            return content(Content::of(&last.ok_or_else(gone)?));
        }
    }
    automations.changed.notify_all();
    content(Content::of(&listed(hub)))
}

#[cfg(test)]
mod tests;
