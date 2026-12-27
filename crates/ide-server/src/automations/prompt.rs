//! Sending the prompt of an automation to an agent in a new tab of its workspace, where every client and the iPhone see
//! it work and answer it; the tab of the run before goes, unless someone wrote in it.

use ide_automations::{Outcome, Run};
use ide_core::explain::Explained;
use ide_session::Prompt;
use ide_thread::actor::{self, Actor};
use ide_thread::{EntryKind, Lane, Notice, Thread};
use ide_wire::{Content, Opening};
use splat_i18n::t;

use crate::automation_book::{Automations, RunId, Working};
use crate::hub::Hub;
use crate::sessions::{self, Asked as Answered};
use crate::tabs::place::Place;
use crate::{launching, tab_calls};

pub(super) struct Asked {
    pub(super) name: String,
    pub(super) agent: String,
    pub(super) text: String,
    pub(super) mode: Option<String>,
}

/// Opens the tab, sends the prompt and has [`look`] wait for its end.
pub(super) fn run(hub: &Hub, run: &RunId, (place, asked): (&Place, Asked), before: Option<Run>) {
    if let Some(tab) = before.and_then(|run| run.tab) {
        tidy(hub, &tab);
    }
    let automations = hub.automations();
    match open(hub, run, place, asked) {
        Ok(working) => {
            let mut state = automations.state();
            (state.book).works_in(&run.automation, run.started, &working.tab);
            state.working.push(working);
            drop(state);
            automations.changed.notify_all();
        }
        Err(why) => automations.end(run, Outcome::Failed, &why.0),
    }
}

fn open(hub: &Hub, run: &RunId, place: &Place, asked: Asked) -> Result<Working, Explained> {
    let by = Actor::of(actor::SERVER);
    let not_installed = || Explained(t("Dieser Agent ist auf dem Server nicht installiert.").to_owned());
    let mut launch = launching::launch(hub.work(), &asked.agent, place).ok_or_else(not_installed)?;
    if asked.mode.is_some() {
        launch.choices.mode = asked.mode;
    }
    let lists_settings = !matches!(launch.path, ide_session::PortablePath::Claude { .. });
    let opening = Opening::Agent {
        agent: asked.agent.clone(),
        launch: Some(Content::of(&launch).map_err(|error| Explained(error.to_string()))?),
    };
    let opened = tab_calls::open_in(hub.work(), place, opening, (Some(asked.name), None), (None, &by))
        .map_err(|why| Explained(why.reason().to_owned()))?;
    let not_started = || Explained(t("Der Agent ist auf dem Server nicht gestartet.").to_owned());
    let session = opened.session.ok_or_else(not_started)?;
    if lists_settings {
        launching::choose_for(hub.work(), session, &asked.agent);
    }
    match sessions::ask_send(hub.agents(), session, Prompt::new(asked.text), (None, &by)) {
        // One whose answer did not come in time may work on it, which the look at its end finds out.
        Answered::Reply(_) | Answered::Unknown => Ok(Working {
            run: run.clone(),
            tab: opened.entry.id,
            session,
        }),
        Answered::Gone => Err(not_started()),
        Answered::NotRun(why) => Err(Explained(why.reason)),
    }
}

/// Closes tab `tab` of an earlier run where nobody but the server wrote.
fn tidy(hub: &Hub, tab: &str) {
    let session = hub.tabs().tab(tab).and_then(|(_, tab)| tab.session);
    let untouched = (session.and_then(|session| sessions::agent(hub.agents(), session)))
        .is_some_and(|agent| is_untouched(&agent.thread));
    if untouched {
        tab_calls::close(hub.work(), tab, &Actor::of(actor::SERVER));
    }
}

fn is_untouched(thread: &Thread) -> bool {
    (thread.entries(&Lane::Main).iter()).all(|entry| match &entry.kind {
        EntryKind::UserMessage(message) => (message.actor.as_ref()).is_none_or(|actor| actor.kind == actor::SERVER),
        _ => true,
    })
}

/// Tells the book of each agent that finished.
pub(super) fn look(hub: &Hub, automations: &Automations) {
    let working = std::mem::take(&mut automations.state().working);
    let mut on = Vec::new();
    for working in working {
        match ended(hub, &working) {
            Some((outcome, output)) => automations.end(&working.run, outcome, &output),
            None => on.push(working),
        }
    }
    automations.state().working.append(&mut on);
}

/// How the agent of `working` ended; none while it works or does not say.
fn ended(hub: &Hub, working: &Working) -> Option<(Outcome, String)> {
    let runs =
        (hub.tabs().tab(&working.tab)).is_some_and(|(_, tab)| tab.session == Some(working.session) && !tab.stopped);
    if !runs {
        return Some((
            Outcome::Failed,
            t("Der Tab der Automation wurde geschlossen.").to_owned(),
        ));
    }
    let agent = sessions::agent(hub.agents(), working.session).filter(|agent| agent.finished > 0)?;
    Some(result(&agent.thread))
}

/// Whether the last turn of `thread` failed, with why or the agent's last words.
fn result(thread: &Thread) -> (Outcome, String) {
    let last_turn = || {
        (thread.entries(&Lane::Main).iter().rev()).take_while(|entry| !matches!(entry.kind, EntryKind::UserMessage(_)))
    };
    let failed = last_turn().find_map(|entry| match &entry.kind {
        EntryKind::Notice(Notice::Error { message, .. }) => Some(message.clone()),
        _ => None,
    });
    if let Some(why) = failed {
        return (Outcome::Failed, why);
    }
    let said = last_turn().find_map(|entry| match &entry.kind {
        EntryKind::AgentMessage(message) => Some(message.markdown.to_string()),
        _ => None,
    });
    (Outcome::Done, said.unwrap_or_default())
}
