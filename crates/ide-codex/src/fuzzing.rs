//! Entry points for the fuzz targets in `fuzz/`.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use ide_process::framing::{self, Line};
use ide_thread::fuzzing::Replay;
use ide_thread::{ErrorKind, RequestState, Status, Thread, ThreadId, Update, UserMessage};
use serde_json::Value;

use crate::capabilities::Capabilities;
use crate::mapping::Mapper;
use crate::protocol::{method, text};
use crate::requests::{self, Offer};
use crate::wire::{Id, Message, RpcError};
use crate::ws;

/// The prefix of a line that stands for what the user did, as in a recording: a message to send, or after `!` the
/// answer to the oldest request, a digit picking its answer and anything else dismissing it.
const USER: &str = ">> ";

/// Reads `bytes` as the session reads the server's output, from a pipe whose pieces the first byte sizes: with its top
/// bit as the shared server's WebSocket, the upgrade's answer first, else line by line as stdio carries it. Each
/// message goes where the session sends it, into a thread that checks every change it reports: notifications through
/// the mapping, the server's requests as questions for the user, and an answer by its id's remainder by five as
/// that of `initialize`, the thread's opening (a resume when the first byte's second bit is set), the models, the
/// account or a turn's start.
pub fn app_server(bytes: &[u8]) {
    let Some((&pick, rest)) = bytes.split_first() else {
        return;
    };
    let mut reader = ide_process::fuzzing::trickle(rest, usize::from(pick % 64) + 1, 64 * 1024);
    let mut session = Session::new(pick & 0x40 != 0);
    if pick & 0x80 != 0 {
        if ws::read_upgrade(&mut reader).is_ok() {
            while let Ok(Some(text)) = ws::read_message(&mut reader, ws::Peer::Server, &mut |_, _| {}) {
                if let Some(message) = Message::parse(&text) {
                    session.dispatch(message);
                }
            }
        }
    } else {
        let mut line = Vec::new();
        while let Ok(Line::Read | Line::TooLong) = framing::read_line(&mut reader, &mut line, ws::MAX_MESSAGE) {
            let Ok(text) = std::str::from_utf8(&line) else {
                break;
            };
            match text.strip_prefix(USER) {
                Some(action) => session.user(action.trim_end()),
                None => {
                    if let Some(message) = Message::parse(text) {
                        session.dispatch(message);
                    }
                }
            }
        }
    }
    session.finish();
}

/// What a session keeps of the server besides its thread.
struct Session {
    mapper: Mapper,
    caps: Capabilities,
    replay: Replay,
    thread: Option<String>,
    resuming: bool,
    asks: BTreeMap<u64, (Id, Offer)>,
    next_ask: u64,
    early: Vec<(Id, String, Value)>,
    clock: SystemTime,
}

impl Session {
    fn new(resuming: bool) -> Session {
        Session {
            mapper: Mapper::new(7),
            caps: Capabilities::default(),
            replay: Replay::new(Thread::new(ThreadId::new(), crate::AGENT, "/")),
            thread: None,
            resuming,
            asks: BTreeMap::new(),
            next_ask: 0,
            early: Vec::new(),
            clock: SystemTime::UNIX_EPOCH,
        }
    }

    fn now(&mut self) -> SystemTime {
        self.clock += Duration::from_millis(250);
        self.clock
    }

    fn apply(&mut self, updates: Vec<Update>) {
        updates.into_iter().for_each(|update| self.replay.apply(update));
    }

    fn dispatch(&mut self, message: Message) {
        match message {
            Message::Response {
                id: Id::Number(id),
                result,
            } => self.answered(id, Ok(&result)),
            Message::Error {
                id: Some(Id::Number(id)),
                error,
            } => self.answered(id, Err(&error)),
            Message::Notification { method, params } => self.notification(&method, &params),
            Message::Request { id, method, params } => self.request(id, &method, &params),
            Message::Response { .. } | Message::Error { .. } => {}
        }
    }

    fn answered(&mut self, id: i64, result: Result<&Value, &RpcError>) {
        let now = self.now();
        match (id.rem_euclid(5), result) {
            (0, Ok(result)) => self.caps.learn_initialize(result),
            (1, Ok(result)) => self.opened(result),
            (2, Ok(result)) => self.caps.learn_models(result),
            (3, Ok(result)) => self.caps.learn_account(result),
            (4, Ok(result)) => {
                if let Some(turn) = result.get("turn").and_then(|t| text(t, "id")) {
                    let key = self.mapper.turn_state().awaited().key.unwrap_or_default();
                    self.mapper.turn_answered(&key, turn);
                }
            }
            (4, Err(error)) => {
                let kind = error.data.as_ref().map_or(ErrorKind::Api, crate::mapping::error_kind);
                let mut updates = self.mapper.error(kind, error.message.clone(), now);
                updates.extend(self.mapper.abandon(now));
                self.apply(updates);
            }
            _ => {}
        }
    }

    /// The answer to `thread/start` or `thread/resume`, as the session's opening takes it.
    fn opened(&mut self, result: &Value) {
        let thread = result.get("thread").unwrap_or(&Value::Null);
        let Some(id) = text(thread, "id").filter(|_| self.thread.is_none()) else {
            return;
        };
        let now = self.now();
        self.caps.learn_thread(result);
        self.mapper.set_thread(id);
        let mut updates = Vec::new();
        if self.resuming {
            updates.extend(self.mapper.history(thread, now));
        }
        let runs = self.mapper.turn().is_some();
        if !runs {
            updates.extend(self.mapper.settle(now));
        }
        updates.push(Update::Session(id.to_string()));
        if let Some(model) = &self.caps.model {
            updates.push(Update::Model(model.clone()));
        }
        updates.push(Update::Effort(self.caps.effort.clone()));
        if let Some(mode) = self.caps.mode() {
            updates.push(Update::Mode(mode.to_string()));
        }
        updates.push(Update::Status(if runs { Status::Running } else { Status::Idle }));
        self.thread = Some(id.to_string());
        self.apply(updates);
    }

    fn notification(&mut self, method: &str, params: &Value) {
        if method == "serverRequest/resolved" {
            if let Some(id) = params
                .get("requestId")
                .and_then(|i| serde_json::from_value::<Id>(i.clone()).ok())
            {
                self.resolved(&id);
            }
            return;
        }
        let now = self.now();
        let (mut updates, _) = self.mapper.notification(method, params, &mut self.caps, now);
        if method == "turn/completed" && !self.asks.is_empty() {
            updates.push(Update::Status(Status::RequiresAction));
        }
        self.apply(updates);
        let (ready, waiting) = std::mem::take(&mut self.early)
            .into_iter()
            .partition(|(_, _, params)| text(params, "threadId").is_some_and(|id| self.mapper.knows_task_thread(id)));
        self.early = waiting;
        for (id, method, params) in ready {
            self.request(id, &method, &params);
        }
    }

    fn request(&mut self, id: Id, method: &str, params: &Value) {
        let child = matches!(
            method,
            method::COMMAND_APPROVAL
                | method::FILE_CHANGE_APPROVAL
                | method::PERMISSIONS_APPROVAL
                | method::USER_INPUT
                | method::ELICITATION
        );
        if child
            && let Some(thread) = text(params, "threadId")
            && !self.mapper.knows_task_thread(thread)
            && self.early.len() < 64
        {
            self.early.push((id, method.to_string(), params.clone()));
            return;
        }
        self.next_ask += 1;
        let now = self.now();
        let ask = format!("p{}", self.next_ask);
        if let Some((offer, updates)) = self.mapper.task_request(&ask, method, params, now) {
            self.asks.insert(self.next_ask, (id, offer));
            self.apply(updates);
        }
    }

    fn resolved(&mut self, id: &Id) {
        self.early.retain(|(early, _, _)| early != id);
        let Some(ask) = self.asks.iter().find(|(_, (asked, _))| asked == id).map(|(n, _)| *n) else {
            return;
        };
        let Some((_, offer)) = self.asks.remove(&ask) else {
            return;
        };
        let mut updates = vec![Update::Resolve {
            key: offer.key,
            state: RequestState::Withdrawn,
        }];
        if self.asks.is_empty() && self.replay.thread().status() == Status::RequiresAction {
            updates.push(Update::Status(if self.mapper.turn_state().is_idle() {
                Status::Idle
            } else {
                Status::Running
            }));
        }
        self.apply(updates);
    }

    /// What the user did: answered the oldest request, or sent a message, which starts a turn or steers the one
    /// running.
    fn user(&mut self, action: &str) {
        let now = self.now();
        if let Some(choice) = action.strip_prefix('!') {
            let Some((_, (_, offer))) = self.asks.pop_first() else {
                return;
            };
            let pick = choice.parse::<usize>().ok().and_then(|n| offer.picks.get(n));
            let _ = requests::response(&offer.kind, pick);
            let decision = pick.map_or(ide_thread::Decision::Denied { message: None }, |p| p.decision());
            let still_asking = !self.asks.is_empty();
            let mut updates = requests::decided(&offer, decision, still_asking);
            if !still_asking && self.mapper.turn_state().is_idle() {
                updates.push(Update::Status(Status::Idle));
            }
            self.apply(updates);
            return;
        }
        let message = UserMessage {
            text: action.to_string(),
            ..UserMessage::default()
        };
        let updates = if self.mapper.turn().is_some() {
            self.mapper.steered(&message, now).1
        } else if self.mapper.turn_state().is_idle() {
            self.mapper.begin_turn(&message, now).1
        } else {
            return;
        };
        self.apply(updates);
    }

    /// The server's output ended, as the session ends.
    fn finish(mut self) {
        let withdrawn = std::mem::take(&mut self.asks)
            .into_values()
            .map(|(_, offer)| Update::Resolve {
                key: offer.key,
                state: RequestState::Withdrawn,
            })
            .collect();
        self.apply(withdrawn);
        let now = self.now();
        let mut updates = Vec::new();
        if self.replay.thread().status() != Status::Idle {
            updates.extend(self.mapper.error(ErrorKind::Process, String::new(), now));
        }
        updates.extend(self.mapper.abandon(now));
        self.apply(updates);
        let updates = self.mapper.end_tasks(now);
        self.apply(updates);
    }
}
