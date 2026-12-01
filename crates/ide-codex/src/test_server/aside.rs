//! Side questions as Codex 0.172 plays them: an ephemeral fork or thread whose `thread/started` follows the reply
//! and names no parent, and a turn on it that streams its answer. Unlike the real server, the side turn first asks
//! for a command, which the client has to decline before the answer comes.

use std::io::Write;

use serde_json::{Value, json};

use super::{Server, thread};

/// What a side turn answers.
pub const ASIDE_ANSWER: &str = "Aside answer";

/// The id of the request a side turn sends.
pub const ASIDE_ASK: u64 = 960;

#[derive(Default)]
pub(super) struct Asides {
    opened: usize,
    threads: Vec<String>,
    /// The side thread and turn waiting for the answer to [`ASIDE_ASK`].
    waiting: Option<(String, String)>,
}

impl<W: Write> Server<W> {
    pub(super) fn aside_request(&mut self, id: &Value, method: &str, params: &Value) -> bool {
        let ephemeral = params["ephemeral"].as_bool() == Some(true);
        let side = params["threadId"]
            .as_str()
            .filter(|t| self.asides.threads.iter().any(|s| s == t))
            .map(str::to_string);
        match (method, side) {
            ("thread/fork" | "thread/start", _) if ephemeral => self.side_thread(id, params, method == "thread/fork"),
            ("turn/start", Some(side)) => {
                let turn = format!("turn-{side}");
                self.reply(id, json!({"turn": {"id": turn, "items": [], "status": "inProgress"}}));
                let started = json!({"threadId": side, "turn": {"id": turn, "items": [], "status": "inProgress"}});
                self.note("turn/started", started);
                self.send(
                    &json!({"id": ASIDE_ASK, "method": "item/commandExecution/requestApproval", "params": {
                    "threadId": side, "turnId": turn, "itemId": "side-c1", "command": "cat secrets.txt",
                    "cwd": "/work", "startedAtMs": 1000}}),
                );
                self.asides.waiting = Some((side, turn));
            }
            ("turn/interrupt", Some(side)) => {
                self.reply(id, json!({}));
                self.asides.waiting = None;
                let turn = params["turnId"].clone();
                self.note(
                    "turn/completed",
                    json!({"threadId": side, "turn": {"id": turn, "items": [], "status": "interrupted"}}),
                );
            }
            ("thread/unsubscribe", Some(side)) => {
                self.asides.threads.retain(|t| *t != side);
                self.reply(id, json!({"status": "unsubscribed"}));
            }
            _ => return false,
        }
        true
    }

    fn side_thread(&mut self, id: &Value, params: &Value, fork: bool) {
        self.asides.opened += 1;
        let side = format!("thr_aside_{}", self.asides.opened);
        self.asides.threads.push(side.clone());
        let mut opened = thread(json!([]), None);
        opened["id"] = json!(side);
        opened["ephemeral"] = json!(true);
        opened["parentThreadId"] = Value::Null;
        opened["forkedFromId"] = if fork { params["threadId"].clone() } else { Value::Null };
        self.reply(
            id,
            json!({"thread": opened, "model": "gpt-5.5", "modelProvider": "openai", "reasoningEffort": "medium",
                   "cwd": "/work", "approvalPolicy": "never", "approvalsReviewer": "user",
                   "sandbox": {"type": "readOnly"}}),
        );
        self.send(&json!({"method": "thread/started", "params": {"thread": opened}, "emittedAtMs": 1}));
    }

    /// The client answered the side turn's request: the answer follows, whatever the decision was.
    pub(super) fn aside_answered(&mut self) {
        let Some((side, turn)) = self.asides.waiting.take() else {
            return;
        };
        let item = json!({"type": "agentMessage", "id": "side-m1", "text": ASIDE_ANSWER});
        let base = json!({"threadId": side, "turnId": turn});
        let with = |extra: Value| {
            let mut params = base.clone();
            if let (Some(params), Value::Object(extra)) = (params.as_object_mut(), extra) {
                params.extend(extra);
            }
            params
        };
        self.note(
            "item/started",
            with(json!({"item": {"type": "agentMessage", "id": "side-m1", "text": ""}})),
        );
        self.note(
            "item/agentMessage/delta",
            with(json!({"itemId": "side-m1", "delta": ASIDE_ANSWER})),
        );
        self.note("item/completed", with(json!({"item": item})));
        self.note(
            "turn/completed",
            json!({"threadId": side, "turn": {"id": turn, "items": [], "status": "completed"}}),
        );
    }
}
