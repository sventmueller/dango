//! Entry points for the fuzz targets in `fuzz/`.

use std::io::BufReader;
use std::time::{Duration, SystemTime};

use ide_thread::fuzzing::Replay;
use ide_thread::{Decision, ErrorKind, RequestState, Status, Thread, ThreadId, Update, UserMessage};
use serde_json::Value;

use crate::capabilities::Capabilities;
use crate::http;
use crate::mapping::{Mapper, text};
use crate::requests::{self, AskKind, Offer, Pick};

/// The session the events are for, as the stream's seeds name it.
const SESSION: &str = "ses_1";

/// The prefix of an event's data that stands for what the user did, as in a recording: a message to send, or after
/// `!` the answer to the oldest request, a digit picking its answer and anything else dismissing it.
const USER: &str = ">> ";

/// Reads `bytes` as the session reads `GET /api/event`, from a pipe whose pieces the first byte sizes: with its top
/// bit as the whole answer, status line and headers first and the body chunked or sized as they say, else as the
/// body alone. Each event goes where the session sends it, into a thread that checks every change it reports:
/// permissions and forms of the session become questions for the user, their replies settle them, and the rest goes
/// through the mapping.
pub fn events(bytes: &[u8]) {
    let Some((&pick, rest)) = bytes.split_first() else {
        return;
    };
    let mut reader = ide_process::fuzzing::trickle(rest, usize::from(pick % 64) + 1, 8 * 1024);
    let mut session = Session::new();
    if pick & 0x80 == 0 {
        session.read(&mut reader);
    } else if let Ok((200, headers)) = http::read_head(&mut reader) {
        session.read(&mut BufReader::new(http::body_reader(reader, &headers)));
    }
    session.finish();
}

/// What a session keeps of the server besides its thread.
struct Session {
    mapper: Mapper,
    caps: Capabilities,
    replay: Replay,
    asks: Vec<(String, Offer)>,
    clock: SystemTime,
}

impl Session {
    fn new() -> Session {
        let mut mapper = Mapper::new(7);
        mapper.set_session(SESSION);
        Session {
            mapper,
            caps: Capabilities::default(),
            replay: Replay::new(Thread::new(ThreadId::new(), crate::AGENT, "/")),
            asks: Vec::new(),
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

    fn read(&mut self, reader: &mut impl std::io::BufRead) {
        while let Some(event) = http::read_event(reader) {
            if let Some(action) = event.data.strip_prefix(USER) {
                self.user(action);
            } else if let Ok(value) = serde_json::from_str::<Value>(&event.data) {
                self.event(&value);
            }
        }
    }

    fn event(&mut self, event: &Value) {
        let kind = text(event, "type").unwrap_or_default();
        let data = event.get("data").unwrap_or(&Value::Null);
        match kind {
            "permission.asked" => return self.asked(data, false),
            "form.created" => return self.asked(data.get("form").unwrap_or(&Value::Null), true),
            "permission.replied" => {
                let decision = match text(data, "reply") {
                    Some("once") => Pick::Once.decision(),
                    Some("always") => Pick::Always.decision(),
                    _ => Pick::Reject.decision(),
                };
                return self.settled(text(data, "requestID"), RequestState::Decided(decision));
            }
            "form.replied" => {
                let answered = RequestState::Decided(Decision::Answered(Vec::new()));
                return self.settled(text(data, "id"), answered);
            }
            "form.cancelled" => return self.settled(text(data, "id"), RequestState::Withdrawn),
            _ => {}
        }
        let now = self.now();
        let (updates, _) = self.mapper.event(event, &mut self.caps, now);
        self.apply(updates);
    }

    fn asked(&mut self, data: &Value, form: bool) {
        if text(data, "sessionID") != Some(SESSION) {
            return;
        }
        let now = self.now();
        let made = if form {
            self.mapper.form(data, now)
        } else {
            self.mapper.permission(data, now)
        };
        let Some((id, offer, updates)) = made else {
            return;
        };
        if self.asks.iter().any(|(known, _)| *known == id) {
            return;
        }
        self.asks.push((id, offer));
        self.apply(updates);
    }

    fn settled(&mut self, id: Option<&str>, outcome: RequestState) {
        let Some(at) = self.asks.iter().position(|(known, _)| Some(known.as_str()) == id) else {
            return;
        };
        let (_, offer) = self.asks.remove(at);
        let mut updates = match outcome {
            RequestState::Decided(decision) => requests::decided(&offer, decision, false),
            other => vec![Update::Resolve {
                key: offer.key,
                state: other,
            }],
        };
        if self.asks.is_empty() && self.replay.thread().status() == Status::RequiresAction {
            updates.push(Update::Status(Status::Running));
        }
        self.apply(updates);
    }

    /// What the user did: answered the oldest request, or sent a message, which starts a turn or steers the one
    /// running.
    fn user(&mut self, action: &str) {
        let now = self.now();
        if let Some(choice) = action.strip_prefix('!') {
            if self.asks.is_empty() {
                return;
            }
            let (_, offer) = self.asks.remove(0);
            let pick = choice.parse::<usize>().ok().and_then(|n| offer.picks.get(n));
            let decision = match (&offer.kind, pick) {
                (AskKind::Permission, Some(pick)) => pick.decision(),
                _ => Decision::Denied { message: None },
            };
            let updates = requests::decided(
                &offer,
                decision,
                self.asks.is_empty() && self.replay.thread().status() == Status::RequiresAction,
            );
            self.apply(updates);
            return;
        }
        let message = UserMessage {
            text: action.to_string(),
            ..UserMessage::default()
        };
        let updates = if self.mapper.is_running() {
            self.mapper.steered(&message, now).1
        } else if self.mapper.turn.is_idle() {
            self.mapper.begin_turn(&message, now).1
        } else {
            return;
        };
        self.apply(updates);
    }

    /// The stream ended, as it does when the server's process is gone.
    fn finish(mut self) {
        let withdrawn = std::mem::take(&mut self.asks)
            .into_iter()
            .map(|(_, offer)| Update::Resolve {
                key: offer.key,
                state: RequestState::Withdrawn,
            })
            .collect();
        self.apply(withdrawn);
        if self.replay.thread().status() != Status::Idle {
            let now = self.now();
            let mut updates = self.mapper.error(ErrorKind::Process, String::new(), now);
            updates.extend(self.mapper.abandon(now));
            self.apply(updates);
        }
    }
}
