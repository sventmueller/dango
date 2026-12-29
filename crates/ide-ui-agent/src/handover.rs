//! Handing a thread over to another agent (E584): a tab of that agent opens in the same folder and gets what the thread
//! holds as its first message, without help of the agent before, which may be at its limit. That one stops first, as
//! two agents must not work in one folder at once.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_thread::{BackgroundKind, EntryKind, Lane, Thread, ThreadId, UserMessage};
use ide_ui_common::util::{main_after, submenu};
use ide_ui_common::workspace_host::Notices;
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSMenuItem, NSView};
use splat_i18n::{t, tf};

use crate::Agent;
use crate::limit_note::Note;
use crate::popup::{index_tag, pop_up};
use crate::source::Source;
use crate::tab::AgentTab;
use crate::tab_menu::menu_item;
use crate::tab_ref::TabRef;

/// How often the agent that hands over is looked at until it rests.
const CHECK: Duration = Duration::from_millis(250);
/// After how many looks in a row it counts as resting: ended work can have it begin another turn at once.
const CALM: u32 = 3;
/// After how many looks it is asked to stop again, later than the ten seconds after which a session ends an agent that
/// is asked again (`ide_session::Driver::stop_turn`).
const AGAIN: u32 = 44;
/// After how many looks its session is ended.
const GIVE_UP: u32 = 100;
/// How many seconds until the server is told again whose thread the new one goes on with, longer each time up to the last.
const PAUSES: [u64; 3] = [1, 3, 10];

/// Has `to` go on with the thread of `tab` in a new tab in the same workspace and folder, titled like it. The new session
/// gets the hand-over as its first message, then the messages that still waited in `tab`; both only once the agent of
/// `tab`, which is stopped, rests. `tab` stays open. `None` for a session the tab did not start, such as a work order's,
/// for the same agent, where there is nothing to hand over and while a hand-over runs.
fn hand_over(tab: &AgentTab, to: &Agent) -> Option<Rc<AgentTab>> {
    let named = tab.identity.agent();
    if tab.is_driven() || to == named || tab.launcher.holds_back() || !has_task(tab) {
        return None;
    }
    let workspace = tab.controller()?;
    let title = Some(tab.title()).filter(|title| *title != tab.identity.untitled());
    let next = (tab.opener).open_unstarted(&workspace, to.clone(), tab.cwd().to_path_buf(), title.as_deref())?;
    let handing = Handing {
        from: TabRef::of(tab),
        to: TabRef::of(&next),
        waiting: take_queue(tab),
        thread: tab.thread_id().clone(),
        last: tab.view_snapshot(),
        agent: named.name().to_owned(),
    };
    workspace.show_notice(&tf("An {} weitergegeben", &[to.name()]));
    next.launcher.awaits.replace(Some(String::new()));
    tab.launcher.yields.set(true);
    if rests(tab) {
        handing.pass_on(0);
    } else {
        stop(tab);
        handing.wait(0, 0);
    }
    Some(next)
}

/// A hand-over that waits for the agent before to rest.
struct Handing {
    from: TabRef,
    to: TabRef,
    /// The user's messages the agent before had not got yet.
    waiting: Vec<UserMessage>,
    thread: ThreadId,
    /// The thread as it was, for when its tab closes meanwhile.
    last: Arc<Thread>,
    agent: String,
}

impl Handing {
    /// Looks after a while whether the agent before rests, after `looks` looks of which the last `calm` found it so.
    fn wait(self, looks: u32, calm: u32) {
        main_after(CHECK, move || {
            let Some(from) = self.from.get() else {
                return self.pass_on(0);
            };
            if rests(&from) {
                if calm + 1 >= CALM {
                    return self.pass_on(0);
                }
                return self.wait(looks + 1, calm + 1);
            }
            if looks >= GIVE_UP {
                end(&from);
                return self.pass_on(0);
            }
            if calm > 0 || (looks > 0 && looks.is_multiple_of(AGAIN)) {
                stop(&from);
            }
            self.wait(looks + 1, 0);
        });
    }

    /// Has the server keep for the new thread what is private in the one before, after `tries` that failed. Only once it
    /// did does the new agent get anything of that thread.
    fn pass_on(mut self, tries: usize) {
        let Some(to) = self.to.get() else {
            return self.finish();
        };
        if let Some(from) = self.from.get() {
            // Read before the server is asked, so that nothing goes along that came into the thread after its answer.
            self.last = from.view_snapshot();
        }
        let Some(workspace) = to.controller() else {
            return self.again(tries);
        };
        let (thread, next) = (self.thread.clone(), to.thread_id().clone());
        let then = move |kept: Result<(), Explained>| match kept {
            Ok(()) => self.finish(),
            Err(why) => {
                if let Some(to) = self.to.get() {
                    self.tell(&to, &why, tries);
                }
                self.again(tries);
            }
        };
        crate::host::host().handed_over(workspace.id(), &thread, &next, Box::new(then));
    }

    fn again(self, tries: usize) {
        main_after(pause(tries), move || self.pass_on(tries + 1));
    }

    /// Says in the new tab why its agent does not begin yet, once also to the window.
    fn tell(&self, to: &AgentTab, why: &Explained, tries: usize) {
        let words = tf(
            "{} beginnt erst, wenn der Server weiß, was aus diesem Gespräch privat bleibt. Die App versucht es weiter. Schließe diesen Tab, um die Weitergabe abzubrechen. {}",
            &[to.identity.agent().name(), &why.0],
        );
        if tries == 0
            && let Some(workspace) = to.controller()
        {
            workspace.show_notice(&tf(
                "Die Weitergabe an {} wartet auf den Server",
                &[to.identity.agent().name()],
            ));
        }
        to.launcher.awaits.replace(Some(words));
        refresh(to);
    }

    /// Sends the hand-over and what waited to the new tab and starts its session.
    fn finish(mut self) {
        let from = self.from.get();
        if let Some(from) = &from {
            // What the user sent while the agent before stopped.
            self.waiting.extend(take_queue(from));
            from.launcher.yields.set(false);
        }
        let Some(to) = self.to.get() else {
            // The user closed the new tab, so what waited is theirs to send again.
            if let Some(from) = &from {
                (self.waiting.iter().rev()).for_each(|message| crate::sending::give_back(from, message));
            }
            return;
        };
        if let Some(from) = &from {
            remember(from, to.identity.agent().name());
        }
        let prompt = asked(&self.last).then(|| UserMessage {
            text: ide_session::handover::prompt(&self.last, &self.agent, None),
            ..UserMessage::default()
        });
        let typed = take_queue(&to);
        to.launcher.awaits.replace(None);
        for message in prompt.into_iter().chain(self.waiting).chain(typed) {
            crate::sending::dispatch(&to, message);
        }
        to.launcher.start(&to);
    }
}

/// How long to wait after `tries` that failed and one more.
fn pause(tries: usize) -> Duration {
    Duration::from_secs(PAUSES.get(tries).or(PAUSES.last()).copied().unwrap_or_default())
}

/// Whether the user asked for anything in `thread`.
fn asked(thread: &Thread) -> bool {
    (thread.entries(&Lane::Main).iter()).any(|entry| matches!(entry.kind, EntryKind::UserMessage(_)))
}

/// Whether the user gave `tab` anything to do, also where its agent did not get it.
fn has_task(tab: &AgentTab) -> bool {
    let state = tab.state.borrow();
    !state.queue().is_empty() || asked(state.thread())
}

/// Takes the messages that wait in `tab` out of its queue and timeline.
pub(crate) fn take_queue(tab: &AgentTab) -> Vec<UserMessage> {
    let queue = tab.state.borrow().queue().to_vec();
    for message in &queue {
        tab.state.borrow_mut().remove_queued(0);
        tab.launcher.not_sent(tab, message);
    }
    if !queue.is_empty() {
        tab.refresh_queue();
    }
    // An id a message got for one agent's session means nothing to another's.
    (queue.into_iter())
        .map(|message| UserMessage {
            message_id: None,
            ..message
        })
        .collect()
}

/// The agents of `thread` that still work beside its turn, by their task ids; a command left running, such as a
/// development server, is none.
fn helpers(thread: &Thread) -> BTreeSet<Option<String>> {
    let subagents = thread.subagents().iter().filter(|sub| !sub.status.is_final());
    let background = (thread.background().iter()).filter(|item| {
        !item.status.is_final() && matches!(item.kind, BackgroundKind::Subagent | BackgroundKind::Workflow)
    });
    (subagents.map(|sub| sub.task_id.clone()))
        .chain(background.map(|item| Some(item.id.clone())))
        .collect()
}

/// Whether no agent works in `tab`.
fn rests(tab: &AgentTab) -> bool {
    let state = tab.state.borrow();
    matches!(state.source(), Source::Idle | Source::Starting(_))
        || (!state.running() && helpers(state.thread()).is_empty())
}

/// Asks the agent of `tab` and those it started to stop.
fn stop(tab: &AgentTab) {
    ide_core::diag::report("stopping a turn", "for another agent that takes over");
    let helpers = helpers(&tab.view_snapshot());
    if tab.state.borrow().running() {
        tab.state.borrow().source().interrupt();
    }
    for task in helpers.into_iter().flatten() {
        tab.stop_task(&task);
    }
}

/// Ends the session of `tab`, whose agent does not stop; the next prompt there starts it again.
fn end(tab: &AgentTab) {
    tab.persist();
    let source = tab.state.borrow_mut().end();
    source.end();
    tab.parking.defer();
    tab.refresh();
}

/// The agents the thread of `tab` can go to: those a new tab in its workspace offers, without its own.
fn others(tab: &AgentTab) -> Vec<Agent> {
    let base = tab.controller().and_then(|c| c.project_root().or_else(|| c.project()));
    let Some((state, base)) = tab.agents().zip(base) else {
        return Vec::new();
    };
    let mut agents = crate::agent_search::agents(&state, &base);
    #[cfg(feature = "own-agent")]
    if !crate::remote_transcript::is_remote(&base)
        && Agent::Own.offered()
        && crate::own_agent::default_choice().is_some()
    {
        let place = agents.iter().take_while(|agent| matches!(agent, Agent::Claude)).count();
        agents.insert(place, Agent::Own);
    }
    agents.retain(|agent| agent != tab.identity.agent());
    agents
}

/// Shows in the head of `tab` whether its thread can be handed over, and the note once its plan's limit is reached.
pub(crate) fn refresh(tab: &AgentTab) {
    let offered = (!tab.is_driven()).then(|| has_task(tab));
    tab.views.header().set_hand_over(offered);
    let limited = offered == Some(true) && crate::limits::rests_at_one(tab) && !others(tab).is_empty();
    let handed = ide_session::handover::handed_to(tab.thread_id().as_str()).map(Note::HandedTo);
    let awaits = tab.launcher.awaits.borrow().clone().filter(|words| !words.is_empty());
    let note = (awaits.map(Note::Awaits)).or(handed).or(limited.then_some(Note::Limit));
    tab.views.show_limit(note.as_ref());
}

/// Keeps that `agent` took the thread of `tab`, and shows it.
fn remember(tab: &AgentTab, agent: &str) {
    ide_session::handover::remember(tab.thread_id().as_str(), Some(agent));
    refresh(tab);
}

/// Adds the agents the thread of `tab` can go to to `menu`; whether there are any.
fn fill(tab: &AgentTab, menu: &NSMenu) -> bool {
    let others = others(tab);
    for (n, agent) in others.iter().enumerate() {
        menu_item(tab, menu, agent.name(), sel!(ideAgentHandOverTo:), index_tag(n));
    }
    let any = !others.is_empty();
    tab.menus.offered.borrow_mut().others = others;
    any
}

/// The menu of the button in the head and of the note about the limit.
pub(crate) fn pop_up_menu(tab: &AgentTab, view: &NSView) {
    let menu = NSMenu::new(tab.mtm);
    menu.setAutoenablesItems(false);
    let heading = menu_item(tab, &menu, t("Weitergeben an"), sel!(ideAgentHandOverTo:), -1);
    heading.setEnabled(false);
    if !fill(tab, &menu) {
        heading.setTitle(&ide_ui_common::util::ns(t("Kein anderer Agent installiert")));
    }
    pop_up(&menu, view);
}

/// The entry of a context menu that hands the thread of `tab` over, with the agents below it; none where there is
/// nothing to hand over or nobody to take it.
pub(crate) fn menu_entry(tab: &AgentTab) -> Option<Retained<NSMenuItem>> {
    if tab.is_driven() || !has_task(tab) {
        return None;
    }
    let (entry, menu) = submenu(tab.mtm, t("Weitergeben an"), Vec::new());
    fill(tab, &menu).then_some(entry)
}

/// Hands the thread of `tab` over to the agent at `index` of the menu shown last.
pub(crate) fn pick(tab: &AgentTab, index: usize) {
    let to = tab.menus.offered.borrow().others.get(index).cloned();
    if let Some(next) = to.and_then(|to| hand_over(tab, &to)) {
        next.focus_composer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_over_the_server_does_not_take_is_tried_again_without_an_end() {
        assert!(pause(0) < pause(1) && pause(1) < pause(2));
        assert_eq!(pause(1000), pause(2));
        assert!(!pause(1000).is_zero());
    }
}
