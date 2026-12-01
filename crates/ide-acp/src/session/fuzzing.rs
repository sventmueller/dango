//! Entry points for the fuzz targets in `fuzz/`.

use std::io::{BufRead, BufReader};
use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::{JsonRpcMessage, RawJsonRpcId, RawJsonRpcMessage, RawJsonRpcResponse, TransportFrame};
use ide_thread::fuzzing::Replay;
use ide_thread::{Decision, ErrorKind, RequestState, Status, Thread, ThreadId, Update, UserMessage};
use serde_json::Value;

use super::{Choice, LINE_LIMIT, Lines, picked};
use crate::capabilities::{Capabilities, Learn};
use crate::mapping::Mapper;

/// The prefix of a line that stands for what the user did, as in a recording: a prompt to send, or after `!` the
/// answer to the oldest permission request, a digit picking its option and anything else cancelling it.
const USER: &str = ">> ";

/// Reads `bytes` as the connection reads the agent's output, from a pipe whose pieces the first byte sizes: through
/// the session's line limit, then line by line as the protocol crate splits and parses them. Each message goes
/// where the session's handlers send it, into a thread that checks every change it reports: `session/update`
/// through the mapping, `session/request_permission` as a question for the user, and an answer by its id's
/// remainder by four as that of `initialize`, `session/new`, `session/prompt` or a changed option.
pub fn messages(bytes: &[u8]) {
    let Some((&pick, rest)) = bytes.split_first() else {
        return;
    };
    let pipe = ide_process::fuzzing::trickle(rest, usize::from(pick % 64) + 1, 4096);
    let mut lines = BufReader::new(Lines::new(pipe, LINE_LIMIT));
    let mut session = Session::new();
    let mut line = Vec::new();
    while lines.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        if line.ends_with(b"\n") {
            line.pop();
            if line.ends_with(b"\r") {
                line.pop();
            }
        }
        let text = String::from_utf8_lossy(&line);
        match text.strip_prefix(USER) {
            Some(action) => session.user(action),
            None => {
                if let TransportFrame::Single(message) = TransportFrame::parse_json(&text) {
                    session.dispatch(message);
                }
            }
        }
        line.clear();
    }
    session.finish();
}

/// A permission request waiting for the user, as the session keeps it.
struct Ask {
    id: String,
    options: Vec<acp::PermissionOption>,
    destructive: bool,
}

/// What a session keeps of the agent besides its thread.
struct Session {
    mapper: Mapper,
    caps: Capabilities,
    replay: Replay,
    asks: Vec<Ask>,
    next_ask: u64,
    clock: SystemTime,
}

impl Session {
    fn new() -> Session {
        Session {
            mapper: Mapper::new(),
            caps: Capabilities::default(),
            replay: Replay::new(Thread::new(ThreadId::new(), "acp", "/")),
            asks: Vec::new(),
            next_ask: 0,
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

    fn dispatch(&mut self, message: RawJsonRpcMessage) {
        match message {
            RawJsonRpcMessage::Notification(notification) => {
                let params = notification.params.map_or(Value::Null, |p| p.into_value());
                if let Ok(notification) = acp::SessionNotification::parse_message(&notification.method, &params) {
                    let now = self.now();
                    let (updates, _) = self.mapper.update(&notification.update, &mut self.caps, now);
                    self.apply(updates);
                }
            }
            RawJsonRpcMessage::Request(request) => {
                let params = request.params.map_or(Value::Null, |p| p.into_value());
                if let Ok(request) = acp::RequestPermissionRequest::parse_message(&request.method, &params) {
                    self.permission(request);
                }
            }
            RawJsonRpcMessage::Response(RawJsonRpcResponse::Result {
                id: RawJsonRpcId::Number(id),
                result,
            }) => self.answered(id, result),
            RawJsonRpcMessage::Response(RawJsonRpcResponse::Error {
                id: RawJsonRpcId::Number(id),
                error,
            }) if id.rem_euclid(4) == 2 => {
                let now = self.now();
                let mut updates = self.mapper.error(ErrorKind::Api, error.message, now);
                updates.push(Update::Status(Status::Idle));
                self.withdraw();
                self.apply(updates);
            }
            RawJsonRpcMessage::Response(_) => {}
        }
    }

    fn permission(&mut self, request: acp::RequestPermissionRequest) {
        if request.options.is_empty() {
            return;
        }
        self.next_ask += 1;
        let id = format!("p{}", self.next_ask);
        let now = self.now();
        let updates = self.mapper.permission(&id, &request.tool_call, &request.options, now);
        let destructive = self.mapper.is_destructive(&request.tool_call);
        self.asks.push(Ask {
            id,
            options: request.options,
            destructive,
        });
        self.apply(updates);
    }

    fn answered(&mut self, id: i64, result: Value) {
        let now = self.now();
        match id.rem_euclid(4) {
            0 => {
                if let Ok(response) = serde_json::from_value::<acp::InitializeResponse>(result) {
                    self.caps.learn_initialize(&response);
                }
            }
            1 => {
                let Ok(opened) = serde_json::from_value::<acp::NewSessionResponse>(result) else {
                    return;
                };
                self.caps.learn_modes(opened.modes.as_ref());
                self.caps
                    .learn_options(opened.config_options.as_deref().unwrap_or_default());
                let mut updates = self.mapper.settle(now);
                updates.push(Update::Session(opened.session_id.0.to_string()));
                if let Some(mode) = &self.caps.mode {
                    updates.push(Update::Mode(mode.clone()));
                }
                updates.extend(self.mapper.options_changed(&self.caps));
                updates.push(Update::Status(Status::Idle));
                self.apply(updates);
            }
            2 => {
                let Ok(response) = serde_json::from_value::<acp::PromptResponse>(result) else {
                    return;
                };
                let mut updates = self.mapper.end_turn(response.stop_reason, now);
                updates.extend(crate::usage::response(&response));
                self.withdraw();
                self.apply(updates);
            }
            _ => {
                if let Ok(response) = serde_json::from_value::<acp::SetSessionConfigOptionResponse>(result) {
                    self.caps.learn_options(&response.config_options);
                    let updates = self.mapper.options_changed(&self.caps);
                    self.apply(updates);
                }
            }
        }
    }

    /// Answers every open permission request as cancelled, as the session does when a turn ends or is cancelled.
    fn withdraw(&mut self) {
        let updates = std::mem::take(&mut self.asks)
            .into_iter()
            .map(|ask| Update::Resolve {
                key: format!("permission-{}", ask.id),
                state: RequestState::Withdrawn,
            })
            .collect();
        self.apply(updates);
    }

    /// What the user did: answered the oldest permission request, or sent a prompt, which starts a turn.
    fn user(&mut self, action: &str) {
        let now = self.now();
        let Some(choice) = action.strip_prefix('!') else {
            let message = UserMessage {
                text: action.to_string(),
                ..UserMessage::default()
            };
            let updates = self.mapper.begin_turn(&message, now);
            self.apply(updates);
            return;
        };
        if self.asks.is_empty() {
            return;
        }
        let ask = self.asks.remove(0);
        let choice = choice.parse::<usize>().map_or(Choice::Dismiss, Choice::Option);
        let decision = match picked(&ask.options, choice, ask.destructive).map(|option| &option.kind) {
            Some(acp::PermissionOptionKind::AllowOnce) => Decision::Allowed {
                always: false,
                edited: false,
            },
            Some(acp::PermissionOptionKind::AllowAlways) => Decision::Allowed {
                always: true,
                edited: false,
            },
            _ => Decision::Denied { message: None },
        };
        let mut updates = vec![Update::Resolve {
            key: format!("permission-{}", ask.id),
            state: RequestState::Decided(decision),
        }];
        if self.asks.is_empty() {
            updates.push(Update::Status(Status::Running));
        }
        self.apply(updates);
    }

    /// The connection closed, as it does when the agent exits.
    fn finish(mut self) {
        self.withdraw();
        if self.replay.thread().status() != Status::Idle {
            let now = self.now();
            let mut updates = self.mapper.error(ErrorKind::Process, String::new(), now);
            updates.push(Update::Status(Status::Idle));
            self.apply(updates);
        }
    }
}
