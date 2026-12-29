//! Sending the prompt of an automation to an agent in a new tab of its workspace, where every client and the iPhone see
//! it work and answer it; the tab of the run before goes, unless someone wrote in it.

use ide_agent_host::finish::asked_by_server;
use ide_automations::{Ending, Need, Report, Run, asking, report};
use ide_core::LockRepairing;
use ide_core::explain::Explained;
use ide_session::{Command, Prompt};
use ide_thread::actor::{self, Actor};
use ide_thread::{EntryKind, Lane, Notice, Thread};
use ide_wire::{Content, Opening};
use splat_i18n::t;

use crate::automation_book::{Automations, RunId, Working, now};
use crate::hub::Hub;
use crate::sessions::{self, Asked as Answered};
use crate::tabs::place::Place;
use crate::{launching, tab_calls};

pub(super) struct Asked {
    pub(super) name: String,
    pub(super) agent: String,
    pub(super) text: String,
    pub(super) mode: Option<String>,
    /// When the run has taken as long as it may, in seconds since 1970.
    pub(super) until: u64,
}

/// Opens the tab, sends the prompt and has [`look`] wait for its end.
pub(super) fn run(hub: &Hub, run: &RunId, (place, asked): (&Place, Asked), before: Option<Run>) {
    if let Some(tab) = before.and_then(|run| run.tab) {
        tidy(hub, &tab);
    }
    let automations = hub.automations();
    match open(hub, run, place, asked) {
        Ok(()) => automations.changed.notify_all(),
        Err(why) => super::end(hub, run, Ending::failed(why.0)),
    }
}

fn open(hub: &Hub, run: &RunId, place: &Place, asked: Asked) -> Result<(), Explained> {
    let by = Actor::of(actor::SERVER);
    let not_installed = || Explained(t("Dieser Agent ist auf dem Server nicht installiert.").to_owned());
    let mut launch = launching::launch(hub.work(), &asked.agent, place).ok_or_else(not_installed)?;
    if asked.mode.is_some() {
        launch.choices.mode = asked.mode;
    }
    let unattended = &hub.tool_server().unattended;
    (unattended.lock_or_reset("the threads of automations")).insert(launch.thread_id().to_string());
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
    let working = Working {
        run: run.clone(),
        tab: opened.entry.id,
        session,
        until: asked.until,
    };
    let send = || match sessions::ask_send(hub.agents(), session, Prompt::new(asking(&asked.text)), (None, &by)) {
        // One whose answer did not come in time may work on it, which the look at its end finds out.
        Answered::Reply(_) | Answered::Unknown => Ok(()),
        Answered::Gone => Err(not_started()),
        Answered::NotRun(why) => Err(Explained(why.reason)),
    };
    begin(hub.automations(), working, send)
}

/// Has `send` give the agent its prompt, which works for its automation from before that on, as its rights go by it.
fn begin(
    automations: &Automations,
    working: Working,
    send: impl FnOnce() -> Result<(), Explained>,
) -> Result<(), Explained> {
    let run = working.run.clone();
    {
        let mut state = automations.state();
        (state.book).works_in(&run.automation, run.started, &working.tab);
        state.working.push(working);
    }
    send().inspect_err(|_| forget(automations, &run))
}

fn forget(automations: &Automations, run: &RunId) {
    automations.state().working.retain(|working| working.run != *run);
}

/// Closes tab `tab` of an earlier run where nobody but the server wrote.
fn tidy(hub: &Hub, tab: &str) {
    let session = hub.tabs().tab(tab).and_then(|(_, tab)| tab.session);
    let untouched = (session.and_then(|session| sessions::agent(hub.agents(), session)))
        .is_some_and(|agent| asked_by_server(&agent.thread));
    if untouched {
        tab_calls::close(hub.work(), tab, &Actor::of(actor::SERVER));
    }
}

/// Tells the book of each agent that finished, and of each that waits for an answer.
pub(super) fn look(hub: &Hub, automations: &Automations) {
    each(automations, |working| {
        if let Some(ending) = ended(hub, working) {
            super::end(hub, &working.run, ending);
            return true;
        }
        let asks = sessions::agent(hub.agents(), working.session)
            .is_some_and(|agent| !agent.thread.pending_requests().is_empty());
        let run = &working.run;
        (automations.state().book).wants(&run.automation, run.started, asks.then_some(Need::Question));
        false
    });
}

/// Takes those off the list that `is_over` says ended. All others stay on it meanwhile, as an agent asks for its rights
/// at any time.
fn each(automations: &Automations, mut is_over: impl FnMut(&Working) -> bool) {
    let working = automations.state().working.clone();
    for working in working.iter().filter(|working| is_over(working)) {
        forget(automations, &working.run);
    }
}

/// How the agent of `working` ended; none while it works or does not say.
fn ended(hub: &Hub, working: &Working) -> Option<Ending> {
    let runs =
        (hub.tabs().tab(&working.tab)).is_some_and(|(_, tab)| tab.session == Some(working.session) && !tab.stopped);
    if !runs {
        return Some(Ending::failed(t("Der Tab der Automation wurde geschlossen.")));
    }
    if let Some(agent) = sessions::agent(hub.agents(), working.session).filter(|agent| agent.finished > 0) {
        return Some(result(&agent.thread));
    }
    if now() < working.until {
        return None;
    }
    let by = Actor::of(actor::SERVER);
    // The next look asks again while the agent's thread does not answer.
    match sessions::ask_command(hub.agents(), working.session, Command::StopTurn, &by) {
        Answered::Reply(_) | Answered::Gone => {
            Some(Ending::failed(t("Der Agent arbeitete zu lange und wurde angehalten.")))
        }
        Answered::NotRun(_) | Answered::Unknown => None,
    }
}

/// How the last turn of `thread` ended, by its error or what the agent's last words report.
fn result(thread: &Thread) -> Ending {
    let last_turn = || {
        (thread.entries(&Lane::Main).iter().rev()).take_while(|entry| !matches!(entry.kind, EntryKind::UserMessage(_)))
    };
    let failed = last_turn().find_map(|entry| match &entry.kind {
        EntryKind::Notice(Notice::Error { message, .. }) => Some(message.clone()),
        _ => None,
    });
    if let Some(why) = failed {
        return Ending::failed(why);
    }
    let said = last_turn().find_map(|entry| match &entry.kind {
        EntryKind::AgentMessage(message) => Some(message.markdown.to_string()),
        _ => None,
    });
    let said = said.unwrap_or_default();
    match report(&said) {
        Report::Nothing => Ending::done(said),
        Report::Finding(_) | Report::Missing => Ending::found(said),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn working(id: &str) -> Working {
        Working {
            run: RunId {
                automation: id.into(),
                started: 1,
            },
            tab: format!("tab-{id}"),
            session: 1,
            until: u64::MAX,
        }
    }

    fn listed(automations: &Automations) -> Vec<String> {
        let state = automations.state();
        let ids = state.working.iter().map(|working| working.run.automation.clone());
        ids.collect()
    }

    #[test]
    fn an_agent_stays_one_of_an_automation_while_the_server_looks_after_it() {
        let automations = Automations::default();
        automations.state().working = vec![working("a"), working("b")];
        each(&automations, |one| {
            assert!(listed(&automations).contains(&"b".to_owned()));
            if one.run.automation == "a" {
                automations.state().working.push(working("c"));
                return true;
            }
            false
        });
        assert_eq!(listed(&automations), ["b", "c"], "what began meanwhile stays");
    }

    #[test]
    fn an_agent_is_one_of_an_automation_before_it_gets_its_prompt() {
        let automations = Automations::default();
        let sent = begin(&automations, working("a"), || {
            assert_eq!(listed(&automations), ["a"]);
            Ok(())
        });
        assert!(sent.is_ok() && listed(&automations) == ["a"]);
        let refused = begin(&automations, working("b"), || Err(Explained("gone".into())));
        assert!(refused.is_err() && listed(&automations) == ["a"]);
    }
}
