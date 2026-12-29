//! What the server itself asks the user in a session's thread, such as whether its agent may push: a card beside those
//! of the agent, which every client answers as it answers them (docs/phase-40.md, E580).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ide_core::explain::Explained;
use ide_core::{Cancel, LockRepairing};
use ide_session::turns::{Progress, TurnAsk, Turns};
use ide_session::{
    AgentPath, AnswerError, Command, Driver, Launch, PermissionReply, PortableLaunch, PortablePath,
    Reply as SessionReply, SessionId, UserChoices, UserRule,
};
use ide_thread::actor::Actor;
use ide_thread::{
    APP_REQUEST, Decision, EntryKind, Lane, PermissionOption, PermissionRequest, RequestState, RuleScope, Status,
    ThreadId, Update,
};
use serde_json::Value;
use splat_i18n::t;

use super::queue::{Kind, Queued};
use super::{Agents, Answer, Book, flush, not_started, watch};

/// What the server asks.
pub struct Question {
    /// The tool the agent called.
    pub tool: &'static str,
    /// The whole question.
    pub title: String,
    pub detail: Option<String>,
    /// What it is about word for word, such as a command.
    pub command: Option<String>,
    /// What allowing it for good covers, where the user can.
    pub always: Option<String>,
    /// Whether only a proven app answers it.
    pub guarded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Once,
    Always,
    /// Refused, with the user's words for the agent.
    Refused(Option<String>),
}

/// A question that waits; `answer` ends without one where the session is gone.
pub struct Waiting {
    pub answer: Receiver<Verdict>,
    session: SessionId,
    request: String,
    guarded: Guarded,
}

/// The ids of the questions only a proven app answers.
pub(super) type Guarded = Arc<Mutex<HashSet<String>>>;

const GUARDED: &str = "the questions only the app answers";

impl Drop for Waiting {
    fn drop(&mut self) {
        (self.guarded.lock_repairing(GUARDED, |_| {})).remove(&self.request);
    }
}

/// Who hears the answers, by the request's id, with the session that is asked.
pub(super) type Hearers = HashMap<String, (SessionId, Sender<Verdict>)>;

impl Question {
    fn card(self, request_id: String) -> PermissionRequest {
        let always = self.always.map(|rule| PermissionOption::AllowAlways {
            suggestion: 0,
            rule,
            scope: RuleScope::ProjectLocal,
        });
        PermissionRequest {
            request_id,
            tool_call: None,
            tool_name: self.tool.to_owned(),
            title: Some(self.title),
            description: self.detail,
            reason: None,
            blocked_path: None,
            input: self
                .command
                .map_or(Value::Null, |command| serde_json::json!({ "command": command })),
            options: [PermissionOption::AllowOnce]
                .into_iter()
                .chain(always)
                .chain([PermissionOption::Deny])
                .collect(),
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }
    }
}

/// The agent of a thread that is there for a question alone.
struct Mute(String);

impl Turns for Mute {
    fn agent(&self) -> &str {
        &self.0
    }

    fn run(&self, _: &TurnAsk, _: &(dyn Fn(Progress) + Sync), _: &Cancel) -> Result<String, Explained> {
        Err(Explained(
            t("Hier arbeitet kein Agent. Beantworte die Frage.").to_owned(),
        ))
    }
}

/// What the book keeps of such a thread, which it never starts again: nothing without an agent's process is released.
fn unstarted(folder: &Path) -> PortableLaunch {
    PortableLaunch {
        path: PortablePath::Claude {
            program: PathBuf::new(),
            remote_control: None,
            rewind: None,
        },
        folder: folder.to_owned(),
        env: Vec::new(),
        model: None,
        effort: None,
        resume: None,
        session_id: None,
        thread: None,
        trusted: false,
        choices: UserChoices::default(),
        checkpoints: false,
        there: None,
        record_traffic: false,
        tools: None,
    }
}

impl Agents {
    /// Opens a thread in `folder` without any agent, to ask the user in before one of the kind `agent` starts; answered
    /// with its session's number.
    pub fn start_asking(&self, folder: PathBuf, agent: &str, answer: Answer<u64>) {
        let mute = Arc::new(Mute(agent.to_owned()));
        self.answered(Kind::Request(0), answer, move |book, answer| {
            let portable = unstarted(&folder);
            let launch = Launch::new(AgentPath::Turns(mute), folder, Vec::new(), UserChoices::default());
            match book.registry.start(launch, Box::new(UserRule)) {
                Ok(session) => {
                    (book.numbered).fetch_max(session.get(), std::sync::atomic::Ordering::Relaxed);
                    if let Some(host) = book.host.upgrade() {
                        host.tabs().numbered(session.get());
                    }
                    book.sessions.started(session, portable, false);
                    watch::keep(book, session);
                    answer.send(session.get());
                }
                Err(error) => answer.refuse(not_started(&error)),
            }
        });
    }

    /// Puts `question` to the user in the thread of session `id`.
    pub fn ask_user(&self, id: u64, question: Question) -> Waiting {
        let (tell, answer) = channel();
        let request = format!("{APP_REQUEST}{}", ThreadId::new());
        let session = SessionId::new(id);
        let waiting = Waiting {
            answer,
            session,
            request: request.clone(),
            guarded: Arc::clone(&self.guarded),
        };
        if question.guarded {
            (self.guarded.lock_repairing(GUARDED, |_| {})).insert(request.clone());
        }
        let job = Box::new(move |book: &mut Book| {
            if let Err(why) = watch::wake(book, session) {
                return ide_core::diag::report("asking the user for an agent", why.reason);
            }
            let Some(driver) = book.registry.get_mut(session) else {
                return;
            };
            book.hearers.insert(request.clone(), (session, tell));
            let card = question.card(request.clone());
            driver.tell(vec![
                Update::Put {
                    lane: Lane::Main,
                    key: Some(request),
                    at: SystemTime::now(),
                    entry: EntryKind::PermissionRequest(card),
                },
                Update::Status(Status::RequiresAction),
            ]);
            flush(book, session);
        });
        self.post(Queued::plain(Kind::Request(0), job).of(session));
        waiting
    }

    /// Whether only a proven app answers `request`.
    pub(super) fn is_guarded(&self, request: &str) -> bool {
        (self.guarded.lock_repairing(GUARDED, |_| {})).contains(request)
    }

    /// Whether a question waits that only a proven app answers.
    pub fn asks_guarded(&self) -> bool {
        !(self.guarded.lock_repairing(GUARDED, |_| {})).is_empty()
    }

    /// Takes a question back that nobody needs an answer to any more.
    pub fn withdraw(&self, waiting: &Waiting) {
        let request = waiting.request.clone();
        let session = waiting.session;
        let job = Box::new(move |book: &mut Book| {
            let asked = book.hearers.remove(&request).is_some();
            if let Some(driver) = book.registry.get_mut(session).filter(|_| asked) {
                settle(driver, &request, RequestState::Withdrawn, None);
                flush(book, session);
            }
        });
        self.post(Queued::plain(Kind::Request(0), job).of(session));
    }
}

/// Takes back what is asked in `session`, whose user stops it: an agent need not cancel the calls of a turn it leaves, and
/// a late yes would still carry one out.
pub(super) fn stopped((session, driver): (SessionId, &mut Driver), hearers: &mut Hearers) {
    let asked = hearers.extract_if(|_, (asked, _)| *asked == session);
    for (request, _) in asked {
        settle(driver, &request, RequestState::Withdrawn, None);
    }
}

/// Lets go of who waits for an answer from a session that no longer runs.
pub(super) fn let_go(book: &mut Book) {
    let registry = &book.registry;
    book.hearers.retain(|_, (session, _)| registry.get(*session).is_some());
}

/// Lays down in the thread how `request` ended; the agent, whose call waited for it, goes on unless something else waits.
fn settle(driver: &mut Driver, request: &str, state: RequestState, by: Option<&Actor>) {
    let others = (driver.thread().pending_requests().iter()).any(|entry| match &entry.kind {
        EntryKind::PermissionRequest(other) => other.request_id != request,
        _ => true,
    });
    let mut updates = vec![Update::Resolve {
        key: request.to_owned(),
        state,
    }];
    updates.extend(by.map(|actor| Update::AnsweredBy {
        request: request.to_owned(),
        actor: actor.clone(),
    }));
    if !others && driver.thread().status() == Status::RequiresAction {
        updates.push(Update::Status(Status::Running));
    }
    driver.tell(updates);
}

/// The answer to `command` where it answers one of the server's own questions; `None` for the agent's.
pub(super) fn answered(
    (session, driver): (SessionId, &mut Driver),
    hearers: &mut Hearers,
    command: &Command,
    by: &Actor,
) -> Option<SessionReply> {
    let Command::AnswerPermission { request, answer } = command else {
        return None;
    };
    if !request.starts_with(APP_REQUEST) {
        return None;
    }
    let refused = || Some(SessionReply::Answered(Err(AnswerError::NoRequest(request.clone()))));
    let card = driver
        .thread()
        .entry_by_key(request)
        .and_then(|entry| match &entry.kind {
            EntryKind::PermissionRequest(card) if card.state == RequestState::Pending => Some(card),
            _ => None,
        });
    let Some(card) = card else {
        return refused();
    };
    let Some(told) = told(card, answer) else {
        return refused();
    };
    if hearers.get(request).is_some_and(|(asked, _)| *asked != session) {
        return refused();
    }
    let Some((_, hearer)) = hearers.remove(request) else {
        // The server that asked it has ended meanwhile.
        settle(driver, request, RequestState::Withdrawn, None);
        return refused();
    };
    settle(driver, request, RequestState::Decided(told.decision), Some(by));
    // The call may have been cancelled this moment.
    let _ = hearer.send(told.verdict);
    if told.stop {
        stopped((session, driver), hearers);
        driver.stop_turn();
    }
    Some(SessionReply::Answered(Ok(())))
}

/// What an answer comes to: for the call that waits, in the thread, and whether the turn stops.
struct Answered {
    verdict: Verdict,
    decision: Decision,
    stop: bool,
}

/// What `answer` says to `card`; `None` where the card does not offer it.
fn told(card: &PermissionRequest, answer: &PermissionReply) -> Option<Answered> {
    let allowed = |always: bool| Answered {
        verdict: if always { Verdict::Always } else { Verdict::Once },
        decision: Decision::Allowed { always, edited: false },
        stop: false,
    };
    let denied = |message: Option<String>, stop: bool| Answered {
        verdict: Verdict::Refused(message.clone()),
        decision: Decision::Denied { message },
        stop,
    };
    Some(match answer {
        PermissionReply::Option(at) => match card.options.get(*at)? {
            PermissionOption::AllowOnce => allowed(false),
            PermissionOption::AllowAlways { .. } => allowed(true),
            PermissionOption::Deny => denied(None, false),
            _ => return None,
        },
        PermissionReply::Allow { input: Some(input), .. } if *input != card.input => {
            let wanted = input.get("command").and_then(Value::as_str);
            let wanted = wanted.map_or_else(|| input.to_string(), str::to_owned);
            Answered {
                verdict: Verdict::Refused(Some(format!("Call the tool again with this instead: {wanted}"))),
                ..denied(None, false)
            }
        }
        PermissionReply::Allow { always, .. } => {
            let offers = |wanted: &usize| {
                (card.options.iter()).any(
                    |option| matches!(option, PermissionOption::AllowAlways { suggestion, .. } if suggestion == wanted),
                )
            };
            if !always.iter().all(offers) {
                return None;
            }
            allowed(!always.is_empty())
        }
        PermissionReply::Deny { reason, stop } => denied(reason.clone(), *stop),
        PermissionReply::Dismiss => denied(None, false),
    })
}

#[cfg(test)]
mod tests;
