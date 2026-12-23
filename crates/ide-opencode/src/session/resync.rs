//! Catching up with the server after a gap in the event stream (`docs/phase-13.md`, C62): the session's
//! messages, the requests that wait and its totals are read again, and the thread is rebuilt from them as a resumed one
//! is.
//!
//! The stream goes on while they are read, so each answer may be older than what the stream told since. A
//! [`Reading`] notes from its beginning what the stream told, and that wins over the answers.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::SystemTime;

use ide_agent_core::Acceptance;
use ide_thread::{EntryId, EntryKind, Lane, Status, ToolPatch, Update};
use serde_json::Value;

use super::events::{TURN_ENDS, show};
use super::open::Waiting;
use super::payload::SessionHead;
use super::{Reply, Session, SessionError, Shared, State, open, reply, unit};
use crate::http::{READ_TIMEOUT, encode};
use crate::mapping::{self, Live, text};

/// What the session told since the server is being asked for all of it again.
#[derive(Debug, Default)]
pub(super) struct Reading {
    /// Tells this reading from a later one that took its place.
    number: u64,
    /// The newest entry as it began.
    since: Option<EntryId>,
    /// The keys of the user's messages the server had not answered as it began.
    unanswered: Vec<String>,
    title: String,
    /// The stream told of the beginning or end of a turn.
    turned: bool,
    /// It told of an end whose beginning the gap swallowed while a message was on its way, so nobody can say yet
    /// whether that turn was the message's.
    unsure: bool,
    /// The newest totals the stream told.
    totals: Option<Update>,
    /// The requests that were settled.
    settled: HashSet<String>,
    /// The sessions whose turn ended, whose requests therefore no longer wait.
    rested: HashSet<String>,
    missed: Vec<(String, ToolPatch)>,
}

impl Reading {
    /// Notes the event `kind` of `session`, which is the session's `own` or a subagent's, and the `updates` it makes.
    pub(super) fn hear(&mut self, kind: &str, session: Option<&str>, own: bool, updates: &[Update], state: &State) {
        if TURN_ENDS.contains(&kind) {
            self.rested.extend(session.map(str::to_owned));
        }
        if own && TURN_ENDS.contains(&kind) {
            self.unsure |= !self.turned && !state.mapper.turn.rests();
            self.turned = true;
        }
        self.turned |= own && kind == "session.execution.started";
        for update in updates {
            match update {
                Update::Tool { key, patch } if state.thread.entry_by_key(key).is_none() => {
                    self.missed.push((key.clone(), patch.clone()));
                }
                Update::Usage(patch) if patch.input_tokens.is_some() => self.totals = Some(update.clone()),
                _ => {}
            }
        }
    }

    pub(super) fn settle(&mut self, request: &str) {
        self.settled.insert(request.to_owned());
    }
}

/// What is left to do after a reading changed the thread.
#[derive(Debug, Default, PartialEq, Eq)]
struct Next {
    /// The user stopped a turn that is now known to run.
    stop: bool,
    /// The server has to be asked once more, as an end came meanwhile that nobody can place.
    again: bool,
}

/// What the server answered.
struct Answers {
    info: Value,
    messages: Vec<Value>,
    waiting: Vec<Waiting>,
}

impl Session {
    /// Reads the session's messages, its waiting permissions and forms and its `Session.Info` from the server again,
    /// on a thread of its own, and rebuilds the thread from them: a turn whose end the gap swallowed ends, requests
    /// that came meanwhile wait, the totals are the server's. The title stays when the server names none. A second
    /// call takes the place of one still reading, which then changes nothing.
    pub fn resync(&self) -> Reply<()> {
        let (answering, reply) = reply::pair(unit, READ_TIMEOUT);
        let shared = self.shared.clone();
        ide_core::thread::detach_answering(
            "opencode-resync",
            answering,
            move |answering| answering.answer(resync(&shared).map(|()| Value::Null)),
            |answering, error| answering.answer(Err(SessionError::NotStarted(ide_agent_core::Cause::new(error)))),
        );
        reply
    }
}

fn resync(shared: &Arc<Shared>) -> Result<(), SessionError> {
    loop {
        let (id, number) = {
            let mut state = shared.core.state();
            let id = state.session_id.clone().ok_or(SessionError::Closed)?;
            (id, state.begin_reading())
        };
        let answers = ask(shared, &id).inspect_err(|_| {
            shared.core.state().reading.take_if(|reading| reading.number == number);
        })?;
        let next = shared.core.change(|state| state.take_answers(number, &id, answers));
        if next.stop {
            shared.interrupt();
        }
        if !next.again {
            return Ok(());
        }
    }
}

fn ask(shared: &Arc<Shared>, id: &str) -> Result<Answers, SessionError> {
    let info = shared.request_now("GET", &format!("/api/session/{}", encode(id)), None)?;
    Ok(Answers {
        info: open::data(info, "session.get")?,
        messages: open::messages(shared, id)?,
        waiting: open::waiting_requests(shared)?,
    })
}

/// Whether the server has not begun to work on its message `id`, as `messages` show.
fn untouched(messages: &[Value], id: &str) -> bool {
    let after = messages.iter().rev().take_while(|m| text(m, "id") != Some(id));
    let mut after = after.filter(|m| matches!(text(m, "type"), Some("assistant" | "idle")));
    let there = messages.iter().any(|m| text(m, "id") == Some(id));
    !there || after.next().is_none()
}

/// The ids of the user's messages in `messages` that the server has worked on.
fn worked(messages: &[Value]) -> HashSet<String> {
    let users = messages.iter().filter(|m| text(m, "type") == Some("user"));
    let ids = users.filter_map(|m| text(m, "id"));
    ids.filter(|id| !untouched(messages, id)).map(str::to_owned).collect()
}

impl State {
    /// Notes from now on what the stream tells while the server is asked; the number of this reading.
    fn begin_reading(&mut self) -> u64 {
        self.readings += 1;
        self.reading = Some(Reading {
            number: self.readings,
            since: mapping::newest(&self.thread),
            unanswered: self.unanswered().collect(),
            title: self.thread.title().to_owned(),
            ..Reading::default()
        });
        self.readings
    }

    /// The keys of the user's messages the server has not answered yet.
    fn unanswered(&self) -> impl Iterator<Item = String> {
        let messages = self.thread.entries(&Lane::Main).iter();
        messages
            .filter(|entry| matches!(entry.kind, EntryKind::UserMessage(_)) && entry.uuid.is_none())
            .filter_map(|entry| entry.key())
            .filter(|key| self.prompts.knows(key) && self.prompts.get(key) == Acceptance::Open)
            .map(str::to_owned)
    }

    /// Rebuilds the thread from what the server `answered` the reading `number`, unless another took its place.
    fn take_answers(&mut self, number: u64, id: &str, answered: Answers) -> (Vec<Update>, Next) {
        let Some(reading) = self.reading.take_if(|reading| reading.number == number) else {
            return (Vec::new(), Next::default());
        };
        let now = SystemTime::now();
        let stop = self.mapper.turn.awaited().stop;
        if !reading.turned {
            let mut asked = self.thread.entries(&Lane::Main).iter().rev();
            let newest = asked.find_map(|entry| match entry.kind {
                EntryKind::UserMessage(_) => entry.uuid.as_deref(),
                _ => None,
            });
            let untouched = newest.is_some_and(|message| untouched(&answered.messages, message));
            self.mapper.turn_read(&answered.info, untouched);
            if !self.mapper.is_running() {
                self.worked = worked(&answered.messages);
            }
        }
        let read = ide_agent_core::json::read::<SessionHead>(&answered.info).title;
        let title = (read.filter(|title| !title.is_empty()))
            .filter(|_| self.thread.title() == reading.title)
            .unwrap_or_else(|| self.thread.title().to_owned());
        let history = self.mapper.history(&answered.messages, now);
        let waiting: Vec<Waiting> = (answered.waiting.into_iter())
            .filter(|asked| !asked.id().is_some_and(|id| reading.settled.contains(id)))
            .filter(|asked| !reading.rested.contains(asked.session()))
            .collect();
        self.drop_answered(&waiting, reading.since);
        let asked = self.asks.iter().map(|(_, offer)| offer.key.clone());
        let live = Live {
            thread: &self.thread,
            since: reading.since,
            keep: asked.chain(reading.unanswered).collect(),
            missed: reading.missed,
        };
        let mut updates = mapping::rebuilt(history, live);
        updates.extend(Some(title).filter(|title| !title.is_empty()).map(Update::Title));
        updates.push(Update::Session(id.to_owned()));
        updates.extend(self.mapper.resumed(now));
        match reading.totals {
            Some(totals) => updates.push(totals),
            None => updates.extend(self.mapper.totals_read(&answered.info)),
        }
        for asked in &waiting {
            updates.extend(show(self, asked));
        }
        if !self.asks.is_empty() {
            updates.push(Update::Status(Status::RequiresAction));
        }
        let next = Next {
            stop: stop && self.mapper.is_running(),
            again: reading.unsure && !self.mapper.turn.rests() && !self.mapper.is_running(),
        };
        (updates, next)
    }

    /// Lets go of the requests that waited as the reading began and are not among those `waiting` at the server; one
    /// whose answer is on its way stays until the server takes it.
    fn drop_answered(&mut self, waiting: &[Waiting], since: Option<EntryId>) {
        let State { asks, thread, .. } = self;
        let gone: Vec<String> = (asks.iter())
            .filter(|(id, offer)| offer.sending.is_none() && !waiting.iter().any(|asked| asked.id() == Some(id)))
            .filter(|(_, offer)| {
                thread
                    .entry_by_key(&offer.key)
                    .is_none_or(|entry| Some(entry.id) <= since)
            })
            .map(|(id, _)| id.to_owned())
            .collect();
        for id in gone {
            asks.take(&id);
        }
    }
}

#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod tests;
