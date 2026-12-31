//! Sending the prompt of an automation to an agent in a new tab of its workspace, where every client and the iPhone see
//! it work and answer it; the tab of the run before goes, unless someone wrote in it.

use std::sync::Arc;

use ide_agent_host::finish::asked_by_server;
use ide_automations::{Ending, Need, Report, Run, report};
use ide_connectors::rights::Marks as Whose;
use ide_core::explain::Explained;
use ide_session::turn::last_outcome;
use ide_session::{Command, Outcome, Prompt};
use ide_thread::actor::{self, Actor};
use ide_thread::{EntryKind, Lane, Thread};
use ide_wire::{Content, Opening};
use splat_i18n::t;

use crate::automation_book::{After, Automations, RunId, Working, now};
use crate::automation_rights::Own;
use crate::hub::Hub;
use crate::sessions::{self, Asked as Answered};
use crate::tabs::place::Place;
use crate::{launching, tab_calls};

pub(super) struct Asked {
    pub(super) name: String,
    pub(super) agent: String,
    pub(super) mode: Option<String>,
    /// All the agent gets.
    pub(super) prompt: String,
    /// Whose content of connected services the prompt holds.
    pub(super) holds: Whose,
    pub(super) own: Own,
    /// When the run has taken as long as it may, in seconds since 1970.
    pub(super) until: u64,
    pub(super) after: Option<Arc<After>>,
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
    let thread = launch.thread_id().to_string();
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
        asks_since: None,
        own: Arc::new(asked.own),
        after: asked.after,
    };
    if let Some(desk) = hub.connectors().desk() {
        desk.threads().add(&thread, asked.holds);
    }
    let send = || match sessions::ask_send(hub.agents(), session, Prompt::new(asked.prompt), (None, &by)) {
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
pub(super) fn look(hub: &Arc<Hub>, automations: &Automations) {
    each(automations, |working| {
        match (ended(hub, working), &working.after) {
            (Some(Ended::Early(ending)), _) => super::end(hub, &working.run, ending),
            (Some(Ended::Said(said, _)), None) => super::end(hub, &working.run, result(said)),
            (Some(Ended::Said(said, whose)), Some(after)) => {
                follow(hub, working.run.clone(), Arc::clone(after), (said, whose));
            }
            (None, _) => {
                let asks = sessions::agent(hub.agents(), working.session)
                    .is_some_and(|agent| !agent.thread.pending_requests().is_empty());
                let run = &working.run;
                let mut state = automations.state();
                (state.book).wants(&run.automation, run.started, asks.then_some(Need::Question));
                if let Some(working) = state.working.iter_mut().find(|working| working.run == *run) {
                    counts(working, asks, now());
                }
                return false;
            }
        }
        true
    });
}

/// Leaves the time the agent of `working` waits for the user out of what its run may take.
fn counts(working: &mut Working, asks: bool, now: u64) {
    match (asks, working.asks_since) {
        (true, None) => working.asks_since = Some(now),
        (false, Some(since)) => {
            working.until = working.until.saturating_add(now.saturating_sub(since));
            working.asks_since = None;
        }
        (true, Some(_)) | (false, None) => {}
    }
}

/// Does what comes `after` the agent of `run` on a thread of its own, as it may wait for a service.
fn follow(hub: &Arc<Hub>, run: RunId, after: Arc<After>, (said, whose): (String, Whose)) {
    let (served, id) = (Arc::clone(hub), run.clone());
    let name = hub.automations().state().book.name(&run.automation).unwrap_or_default();
    // The server's end waits for these like for a script.
    hub.automations().state().scripts.push(name.clone());
    let done = move |hub: &Hub, run: &RunId, ending: Ending| {
        let mut state = hub.automations().state();
        if let Some(at) = state.scripts.iter().position(|one| *one == name) {
            state.scripts.swap_remove(at);
        }
        drop(state);
        super::end(hub, run, ending);
    };
    let ends = done.clone();
    let steps = move || ends(&served, &id, after(&said, whose));
    if let Err(unstarted) = ide_core::thread::detach("server-automation-steps", steps) {
        done(hub, &run, Ending::failed(unstarted.error.to_string()));
    }
}

/// Takes those off the list that `is_over` says ended. All others stay on it meanwhile, as an agent asks for its rights
/// at any time.
fn each(automations: &Automations, mut is_over: impl FnMut(&Working) -> bool) {
    let working = automations.state().working.clone();
    for working in working.iter().filter(|working| is_over(working)) {
        forget(automations, &working.run);
    }
}

/// How an agent ended.
enum Ended {
    /// Without a result.
    Early(Ending),
    /// With its last words, and whose content was in its context.
    Said(String, Whose),
}

/// How the agent of `working` ended; none while it works or does not say.
fn ended(hub: &Hub, working: &Working) -> Option<Ended> {
    let failed = |why: &str| Some(Ended::Early(Ending::failed(why)));
    // Only the user closes the tab of an agent that works; one that ended by itself leaves it there.
    let Some((_, tab)) = hub.tabs().tab(&working.tab) else {
        let why = t("Der Tab der Automation wurde geschlossen.");
        return Some(Ended::Early(Ending::stopped(why)));
    };
    if tab.session != Some(working.session) || tab.stopped {
        return failed(t("Der Agent wurde beendet, bevor er fertig war."));
    }
    if let Some(agent) = sessions::agent(hub.agents(), working.session).filter(|agent| agent.finished > 0) {
        let desk = hub.connectors().desk();
        let whose = desk.map_or(Whose::BOTH, |desk| desk.threads().of(agent.thread.id().as_str()));
        return Some(match last_words(&agent.thread) {
            Ok(said) => Ended::Said(said, whose),
            Err(ending) => Ended::Early(ending),
        });
    }
    if working.asks_since.is_some() || now() < working.until {
        return None;
    }
    let by = Actor::of(actor::SERVER);
    // The next look asks again while the agent's thread does not answer.
    match sessions::ask_command(hub.agents(), working.session, Command::StopTurn, &by) {
        Answered::Reply(_) | Answered::Gone => failed(t("Der Agent arbeitete zu lange und wurde angehalten.")),
        Answered::NotRun(_) | Answered::Unknown => None,
    }
}

/// What the agent of `thread` said last in its last turn, or how the run ended without that. An error the agent got
/// over is none.
fn last_words(thread: &Thread) -> Result<String, Ending> {
    match last_outcome(thread) {
        Outcome::Succeeded => {}
        Outcome::Failed(why) => return Err(Ending::failed(why)),
        Outcome::Cancelled => return Err(Ending::stopped(t("Der Agent wurde angehalten, bevor er fertig war."))),
        Outcome::ConnectionLost => {
            return Err(Ending::failed(t(
                "Die Verbindung zum Agenten brach ab, bevor er fertig war.",
            )));
        }
    }
    let last_turn =
        (thread.entries(&Lane::Main).iter().rev()).take_while(|entry| !matches!(entry.kind, EntryKind::UserMessage(_)));
    let said = last_turn.filter_map(|entry| match &entry.kind {
        EntryKind::AgentMessage(message) => Some(message.markdown.trim()),
        _ => None,
    });
    let said = said.map(str::to_owned).find(|said| !said.is_empty());
    said.ok_or_else(|| Ending::failed(t("Der Agent endete ohne Antwort.")))
}

/// How a run ended whose agent `said` this last.
fn result(said: String) -> Ending {
    match report(&said) {
        Report::Nothing => Ending::done(said),
        Report::Failed(_) => Ending::failed(said),
        Report::Finding(_) | Report::Missing => Ending::found(said),
    }
}

#[cfg(test)]
mod tests {
    use ide_automations::Outcome as Automated;
    use ide_thread::{AgentMessage, ErrorKind, Notice, ThreadId, Update, UserMessage};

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
            asks_since: None,
            own: Arc::default(),
            after: None,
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

    fn thread(last: &[EntryKind]) -> Thread {
        let mut thread = Thread::new(ThreadId::new(), "claude", "/tmp");
        let asked = EntryKind::UserMessage(UserMessage {
            text: "Look.".into(),
            ..UserMessage::default()
        });
        for (at, entry) in std::iter::once(&asked).chain(last).enumerate() {
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: Some(at.to_string()),
                at: std::time::SystemTime::UNIX_EPOCH,
                entry: entry.clone(),
            });
        }
        thread
    }

    fn said(text: &str) -> EntryKind {
        EntryKind::AgentMessage(AgentMessage {
            markdown: text.into(),
            ..AgentMessage::default()
        })
    }

    fn error() -> EntryKind {
        EntryKind::Notice(Notice::Error {
            kind: ErrorKind::Other,
            message: "overloaded".into(),
        })
    }

    #[test]
    fn an_agent_that_did_not_come_to_its_end_has_no_result() {
        let half = || said("I begin.");
        let outcome = |last: &[EntryKind]| last_words(&thread(last)).map_err(|ending| (ending.outcome, ending.need));
        let failed = Err((Automated::Failed, Some(Need::Failure)));
        assert_eq!(outcome(&[half(), error()]), failed);
        let cut = EntryKind::Notice(Notice::Stopped {
            reason: "shutdown".into(),
        });
        assert_eq!(outcome(&[half(), cut]), failed);
        assert_eq!(outcome(&[]), failed, "it said nothing at all");
        let stopped = EntryKind::Notice(Notice::Interrupted);
        assert_eq!(outcome(&[half(), stopped]), Err((Automated::Stopped, None)));
        let over = outcome(&[error(), said("Done.")]);
        assert_eq!(over, Ok("Done.".to_owned()), "it got over the error");
    }

    #[test]
    fn an_agent_says_itself_that_it_could_not_do_its_work() {
        let ended = |said: &str| {
            let ending = result(said.to_owned());
            (ending.outcome, ending.need)
        };
        assert_eq!(
            ended("RESULT FAILED: No access."),
            (Automated::Failed, Some(Need::Failure))
        );
        assert_eq!(ended("RESULT: Two tests fail."), (Automated::Done, Some(Need::Finding)));
        assert_eq!(ended("RESULT: nothing"), (Automated::Done, None));
        assert_eq!(ended("Done."), (Automated::Done, Some(Need::Finding)));
    }

    #[test]
    fn the_time_an_agent_waits_for_the_user_is_not_the_runs() {
        let mut one = Working {
            until: 100,
            ..working("a")
        };
        counts(&mut one, true, 90);
        counts(&mut one, true, 95);
        assert_eq!((one.until, one.asks_since), (100, Some(90)));
        counts(&mut one, false, 500);
        assert_eq!((one.until, one.asks_since), (510, None));
        counts(&mut one, false, 505);
        assert_eq!(one.until, 510);
    }
}
