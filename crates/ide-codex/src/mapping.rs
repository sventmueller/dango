//! How the server's notifications change the thread (E147, B2); `docs/codex.md` has the table this
//! follows. Items are keyed by turn and item id, which Codex keeps unique, so a session continuing a thread another one
//! filled never overwrites its entries; what the thread model has no place for is ignored, never guessed at.
#![deny(clippy::indexing_slicing)]

mod cards;
mod code_mode;
mod tasks;
mod usage;

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use ide_agent_core::Turn;
use ide_agent_core::json::{read, since_epoch, with_details};
use ide_agent_core::mapping::Keys;
use ide_thread::{
    Activity, AgentMessage, EntryKind, ErrorKind, InfoLevel, Lane, Notice, Status, Thought, Todo, TodoStatus,
    ToolPatch, Update, UserMessage,
};
use serde_json::Value;

use crate::account::Account;
use crate::capabilities::Capabilities;
use crate::protocol::{
    ContentPart, ErrorNotification, Item, ItemDelta, ItemNotification, Named, PatchNotification, PlanNotification,
    PlanStep, RateLimitsNotification, ThreadHistory, TurnError, TurnNotification,
};

pub(crate) use ide_agent_core::mapping::put;
pub(crate) use tasks::{Stop, nested, prefix};
pub(crate) use usage::{snapshot as rate_limit_snapshot, subscription as usage_subscription};

/// The most command output a card keeps while it streams; older output is dropped from the front.
const OUTPUT_LIMIT: usize = 512 * 1024;

/// What the mapper remembers of an item that has started and not completed.
#[derive(Debug, Clone, PartialEq)]
enum Open {
    /// An agent message or a proposed plan, streaming.
    Text,
    /// Reasoning, streaming its summary or, until one comes, its raw text.
    Thought { summary: bool, raw: bool, parts: u64 },
    /// A tool card, with the end of the command output so far, which a command that goes to the background starts with.
    Tool { output: ide_thread::Text },
}

/// Turns what the server reports into changes of the thread.
#[derive(Debug, Default)]
pub struct Mapper {
    keys: Keys,
    pub(crate) thread: Option<String>,
    turn: Turn<String>,
    /// The turn that ended last, which a late answer to `turn/start` must not bring back.
    ended: Option<String>,
    /// The keys of the user messages this session sent in the running turn, which the server echoes as `clientId`.
    sent: Vec<String>,
    open: HashMap<String, Open>,
    /// An error notice was shown for the running turn, so its failed end adds no second one.
    failed: bool,
    /// The turn of the user message chained last, which the next one follows.
    chained: Option<String>,
    usage: usage::Tally,
    diff: Option<String>,
    tasks: tasks::Tasks,
    code_mode: code_mode::CodeMode,
}

/// The time of a `...AtMs` field, else `fallback`.
fn at_ms(ms: Option<u64>, fallback: SystemTime) -> SystemTime {
    ms.and_then(|ms| since_epoch(Duration::from_millis(ms)))
        .unwrap_or(fallback)
}

fn item_key(turn: &str, item: &str) -> String {
    format!("item:{turn}:{item}")
}

/// The text a user message item holds; images and mentions have none.
fn user_text(content: &[ContentPart]) -> String {
    content
        .iter()
        .filter(|c| c.kind.as_deref() == Some("text"))
        .filter_map(|c| c.text.as_deref())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The kind of error notice an error the server reports stands for, from the JSON-RPC error's data.
pub(crate) fn error_kind(error: &Value) -> ErrorKind {
    read::<TurnError>(error).kind()
}

impl TurnError {
    /// The kind of error notice the error stands for.
    fn kind(&self) -> ErrorKind {
        match self.codex_error_info.0.as_deref() {
            Some("unauthorized") => ErrorKind::Auth,
            Some("contextWindowExceeded" | "sessionBudgetExceeded" | "tooManyDenials" | "activeTurnNotSteerable") => {
                ErrorKind::Turn
            }
            Some("sandboxError") => ErrorKind::Other,
            _ => ErrorKind::Api,
        }
    }

    /// The message, with its details.
    fn text(&self) -> String {
        with_details(
            self.message.as_deref().unwrap_or_default(),
            self.additional_details.as_deref(),
        )
    }
}

fn todos(plan: &[PlanStep]) -> Vec<Todo> {
    plan.iter()
        .filter_map(|step| {
            Some(Todo {
                content: step.step.clone()?,
                active_form: None,
                status: match step.status.as_deref() {
                    Some("inProgress") => TodoStatus::InProgress,
                    Some("completed") => TodoStatus::Completed,
                    _ => TodoStatus::Pending,
                },
            })
        })
        .collect()
}

impl Mapper {
    /// A mapper whose own keys carry `origin`, such as the time its session started, so that they differ from those
    /// of every other mapper that filled the same thread.
    pub fn new(origin: u64) -> Mapper {
        Mapper {
            keys: Keys::new(origin),
            ..Mapper::default()
        }
    }

    /// Takes notifications for `thread` and its subagents; unrelated threads are left out.
    pub fn set_thread(&mut self, thread: &str) {
        self.thread = Some(thread.to_string());
    }

    /// The latest unified diff of everything the running or last turn changed.
    pub fn diff(&self) -> Option<&str> {
        self.diff.as_deref()
    }

    /// The turn's id, once the server named it.
    pub fn turn(&self) -> Option<&str> {
        self.turn.id().map(String::as_str)
    }

    /// Where the thread's own turn stands.
    pub(crate) fn turn_state(&self) -> &Turn<String> {
        &self.turn
    }

    /// The user stops a turn that has not begun.
    pub(crate) fn stop_once_begun(&mut self) {
        self.turn.stop_once_begun();
    }

    /// The id `turn/start` answered message `key` with, unless the turn's notifications came first.
    pub(crate) fn turn_answered(&mut self, key: &str, turn: &str) {
        if self.ended.as_deref() == Some(turn) {
            self.turn.refused(key);
        } else {
            self.turn.answered(key, turn.to_string());
        }
    }

    /// `turn/start` for message `key` failed; false where the turn began all the same.
    pub(crate) fn turn_refused(&mut self, key: &str) -> bool {
        self.turn.refused(key)
    }

    /// The id of the `n`th request this session puts to the user.
    pub(crate) fn request_id(&self, n: u64) -> String {
        self.keys.request(n)
    }

    pub(crate) fn key(&mut self, prefix: &str) -> String {
        self.keys.next(prefix)
    }

    /// Ends the text and reasoning that stream now.
    pub(crate) fn settle(&mut self, at: SystemTime) -> Vec<Update> {
        let mut keys: Vec<String> = self
            .open
            .iter()
            .filter(|(_, open)| !matches!(open, Open::Tool { .. }))
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        for key in &keys {
            self.open.remove(key);
        }
        ide_agent_core::mapping::finish_all(keys, at)
    }

    /// A message the user sent, which starts a turn; the key it returns goes out as `clientUserMessageId`.
    pub(crate) fn begin_turn(&mut self, message: &UserMessage, at: SystemTime) -> (String, Vec<Update>) {
        let key = self.key("user");
        self.turn.start(&key);
        self.sent = vec![key.clone()];
        self.failed = false;
        let mut out = self.settle(at);
        out.push(put(key.clone(), at, EntryKind::UserMessage(message.clone())));
        out.push(Update::Status(Status::Running));
        (key, out)
    }

    /// A message the thread shows under `key` already, which starts a turn now.
    pub(crate) fn begin_shown(&mut self, key: &str, at: SystemTime) -> Vec<Update> {
        self.turn.start(key);
        self.sent = vec![key.to_string()];
        self.failed = false;
        let mut out = self.settle(at);
        out.push(Update::Status(Status::Running));
        out
    }

    /// A message the thread shows under `key` already, added to the running turn.
    pub(crate) fn steered_shown(&mut self, key: &str) {
        self.sent.push(key.to_string());
    }

    /// Input added to the running turn.
    pub(crate) fn steered(&mut self, message: &UserMessage, at: SystemTime) -> (String, Vec<Update>) {
        let key = self.key("user");
        self.sent.push(key.clone());
        (key.clone(), vec![put(key, at, EntryKind::UserMessage(message.clone()))])
    }

    /// The turn is over without the server saying so, such as when `turn/start` failed or the process ended.
    pub(crate) fn abandon(&mut self, at: SystemTime) -> Vec<Update> {
        self.turn = Turn::Idle;
        self.code_mode.clear();
        self.sent.clear();
        let mut out = self.settle(at);
        out.extend([
            Update::Activity(None),
            Update::WithdrawPreviews { lane: None },
            Update::Status(Status::Idle),
        ]);
        out
    }

    /// A failure to show in the thread, such as a turn the server refused.
    pub(crate) fn error(&mut self, kind: ErrorKind, message: String, at: SystemTime) -> Vec<Update> {
        let mut out = self.settle(at);
        out.push(self.keys.error(kind, message, at));
        out
    }

    fn notice(&mut self, level: InfoLevel, text: String, at: SystemTime) -> Update {
        let key = self.key("notice");
        put(key, at, EntryKind::Notice(Notice::Info { level, text }))
    }

    /// The conversation of a resumed thread, as `thread/resume` answered it: what the thread showed goes first.
    pub(crate) fn history(&mut self, thread: &Value, at: SystemTime) -> Vec<Update> {
        self.tasks = tasks::Tasks::default();
        let thread: ThreadHistory = read(thread);
        let mut out = vec![Update::Clear];
        for turn in thread.turns.iter() {
            let Some(id) = turn.id.as_deref() else {
                continue;
            };
            let started = turn
                .started_at
                .and_then(|s| since_epoch(Duration::from_secs(s)))
                .unwrap_or(at);
            for item in &turn.items {
                let item_at = at_ms(item.started_at_ms, started);
                let ended = at_ms(item.completed_at_ms, item_at);
                if let Some(parsed) = &item.item {
                    out.extend(self.item_started(parsed, id, item_at));
                    out.extend(self.item_completed(parsed, id, ended));
                    out.extend(self.tasks.item(parsed, self.thread.as_deref(), ended));
                }
            }
            if turn.status.as_deref() == Some("failed")
                && let Some(error) = &turn.error
            {
                out.extend(self.error(error.kind(), error.text(), started));
            }
        }
        out.extend(self.settle(at));
        if let Some(name) = thread.name.filter(|n| !n.is_empty()) {
            out.push(Update::Title(name));
        }
        out
    }

    /// Maps one notification; `caps` learns what changed about the session, and the flag says whether it did.
    pub fn notification(
        &mut self,
        method: &str,
        params: &Value,
        caps: &mut Capabilities,
        at: SystemTime,
    ) -> (Vec<Update>, bool) {
        if method == "thread/started" {
            return (self.tasks.started(params, self.thread.as_deref(), at), false);
        }
        if let (Some(ours), Some(theirs)) = (&self.thread, read::<ItemDelta>(params).thread_id)
            && *ours != theirs
        {
            return (self.tasks.notification(method, params, at), false);
        }
        let (mut updates, learned) = self.own_notification(method, params, caps, at);
        if matches!(method, "item/started" | "item/completed")
            && let Some(item) = read::<ItemNotification>(params).item
        {
            updates.extend(self.tasks.item(&item, self.thread.as_deref(), at));
        }
        updates.extend(self.tasks.observe(method, params, at));
        (updates, learned)
    }

    fn own_notification(
        &mut self,
        method: &str,
        params: &Value,
        caps: &mut Capabilities,
        at: SystemTime,
    ) -> (Vec<Update>, bool) {
        let updates = match method {
            "turn/started" => self.turn_started(params),
            "turn/completed" => self.turn_completed(params, at),
            "item/started" => self.item_notification(params, at, true),
            "item/completed" => self.item_notification(params, at, false),
            "item/agentMessage/delta" | "item/plan/delta" => self.text_delta(params, at),
            "item/reasoning/summaryTextDelta" => self.thought_delta(params, true, at),
            "item/reasoning/textDelta" => self.thought_delta(params, false, at),
            "item/reasoning/summaryPartAdded" => self.thought_part(params),
            "item/commandExecution/outputDelta" => self.output_delta(params),
            "rawResponseItem/completed" => self.code_mode.raw_item(params, at),
            "item/fileChange/patchUpdated" => self.patch_updated(params),
            "turn/plan/updated" => self.plan(params, at),
            "turn/diff/updated" => {
                self.diff = read::<Named>(params).diff;
                Vec::new()
            }
            "thread/tokenUsage/updated" => self.usage.token_usage(params),
            "account/rateLimits/updated" => usage::snapshot(&read::<RateLimitsNotification>(params).rate_limits, at),
            "thread/name/updated" => read::<Named>(params)
                .thread_name
                .map(Update::Title)
                .into_iter()
                .collect(),
            "error" => self.error_notification(params, at),
            "model/rerouted" => return self.rerouted(params, caps, at),
            "account/updated" => return (account_updated(params, caps), true),
            "warning" | "configWarning" => self.warning(params, InfoLevel::Warning, at),
            "deprecationNotice" => self.warning(params, InfoLevel::Notice, at),
            _ => Vec::new(),
        };
        (updates, false)
    }

    fn turn_started(&mut self, params: &Value) -> Vec<Update> {
        if let Some(id) = read::<TurnNotification>(params).turn.id {
            self.turn.started(id);
        }
        self.usage.turn_started();
        vec![Update::Status(Status::Running)]
    }

    fn turn_completed(&mut self, params: &Value, at: SystemTime) -> Vec<Update> {
        let turn = read::<TurnNotification>(params).turn;
        let mut out = self.settle(at);
        match turn.status.as_deref() {
            Some("interrupted") => {
                let key = self.key("notice");
                out.push(put(key, at, EntryKind::Notice(Notice::Interrupted)));
            }
            Some("failed") if !self.failed => {
                let error = turn.error.unwrap_or_default();
                let message = Some(error.text())
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| "failed".into());
                out.extend(self.error(error.kind(), message, at));
            }
            _ => {}
        }
        let duration = turn.duration_ms.map(Duration::from_millis);
        out.extend(self.usage.turn_completed(duration));
        out.extend([
            Update::Activity(None),
            Update::WithdrawPreviews { lane: Some(Lane::Main) },
        ]);
        self.ended = self.turn.ended().or(turn.id);
        // An older turn's end leaves the one that is on its way.
        out.extend(self.turn.rests().then_some(Update::Status(Status::Idle)));
        self.code_mode.clear();
        if self.turn.is_idle() {
            self.sent.clear();
        }
        self.failed = false;
        out
    }

    fn item_notification(&mut self, params: &Value, at: SystemTime, started: bool) -> Vec<Update> {
        let note: ItemNotification = read(params);
        let (Some(turn), Some(parsed)) = (note.turn_id, note.item) else {
            return Vec::new();
        };
        let time = if started {
            note.started_at_ms
        } else {
            note.completed_at_ms
        };
        let at = at_ms(time, at);
        if let Item::CommandExecution { command, .. } = &parsed {
            self.code_mode.reported(command);
        }
        if started {
            self.item_started(&parsed, &turn, at)
        } else {
            self.item_completed(&parsed, &turn, at)
        }
    }

    fn user_item(
        &mut self,
        key: String,
        turn: &str,
        content: &[ContentPart],
        client: Option<&str>,
        at: SystemTime,
    ) -> Vec<Update> {
        if let Some(sent) = client.filter(|c| self.sent.iter().any(|s| s == c)) {
            return vec![self.chain(sent.to_string(), turn)];
        }
        let message = UserMessage {
            text: user_text(content),
            ..UserMessage::default()
        };
        let key = client.map_or(key, |c| format!("user:{c}"));
        vec![
            put(key.clone(), at, EntryKind::UserMessage(message)),
            self.chain(key, turn),
        ]
    }

    /// Names the turn of the user message `key`, which `thread/revert` takes to drop it and every later one. One added
    /// to a turn follows nothing, as a revert would also drop what the turn began with.
    fn chain(&mut self, key: String, turn: &str) -> Update {
        let last = self.chained.replace(turn.to_string()).unwrap_or_default();
        Update::Chain {
            key,
            uuid: turn.to_string(),
            follows: (last != turn).then_some(last),
        }
    }

    fn item_started(&mut self, item: &Item, turn: &str, at: SystemTime) -> Vec<Update> {
        let Some(key) = item.id().map(|id| item_key(turn, id)) else {
            return Vec::new();
        };
        match item {
            Item::CollabAgentToolCall { tool, .. } if tool == "spawnAgent" => Vec::new(),
            Item::UserMessage { content, client_id, .. } => {
                self.user_item(key, turn, content, client_id.as_deref(), at)
            }
            Item::AgentMessage { text, .. } | Item::Plan { text, .. } => {
                self.open.insert(key.clone(), Open::Text);
                let entry = EntryKind::AgentMessage(AgentMessage {
                    markdown: text.as_str().into(),
                    streaming: true,
                });
                vec![put(key, at, entry)]
            }
            Item::Reasoning { .. } => {
                self.open.insert(
                    key.clone(),
                    Open::Thought {
                        summary: false,
                        raw: false,
                        parts: 0,
                    },
                );
                vec![put(
                    key,
                    at,
                    EntryKind::Thought(Thought {
                        streaming: true,
                        ..Thought::default()
                    }),
                )]
            }
            Item::ContextCompaction { .. } => vec![Update::Activity(Some(Activity::Compacting))],
            Item::EnteredReviewMode { .. } | Item::ExitedReviewMode { .. } | Item::Other => Vec::new(),
            tool => match cards::card(tool) {
                Some(card) => {
                    let ended = card.is_over();
                    self.open.insert(
                        key.clone(),
                        Open::Tool {
                            output: ide_thread::Text::new(),
                        },
                    );
                    vec![put(key, at, EntryKind::ToolCall(card.call(at, ended)))]
                }
                None => Vec::new(),
            },
        }
    }

    fn item_completed(&mut self, item: &Item, turn: &str, at: SystemTime) -> Vec<Update> {
        let Some(key) = item.id().map(|id| item_key(turn, id)) else {
            return Vec::new();
        };
        let known = self.open.remove(&key);
        match item {
            Item::CollabAgentToolCall { tool, .. } if tool == "spawnAgent" => Vec::new(),
            Item::UserMessage { content, client_id, .. } => {
                self.user_item(key, turn, content, client_id.as_deref(), at)
            }
            Item::AgentMessage { text, .. } | Item::Plan { text, .. } => {
                let mut out = Vec::new();
                if known.is_none() {
                    out.push(put(key.clone(), at, EntryKind::AgentMessage(AgentMessage::default())));
                }
                out.push(Update::Finish {
                    key,
                    text: Some(text.clone()),
                    at,
                });
                out
            }
            Item::Reasoning { summary, content, .. } => {
                let mut out = Vec::new();
                if known.is_none() {
                    out.push(put(key.clone(), at, EntryKind::Thought(Thought::default())));
                }
                let full = if summary.is_empty() { content } else { summary };
                let text = Some(full.join("\n\n")).filter(|t| !t.is_empty());
                out.push(Update::Finish { key, text, at });
                out
            }
            Item::ContextCompaction { .. } => {
                let notice = Notice::Compaction {
                    manual: false,
                    tokens_before: self.usage.context_used().unwrap_or_default(),
                    tokens_after: None,
                };
                vec![Update::Activity(None), put(key, at, EntryKind::Notice(notice))]
            }
            Item::EnteredReviewMode { review, .. } | Item::ExitedReviewMode { review, .. } => {
                vec![put(
                    key,
                    at,
                    EntryKind::Notice(Notice::Info {
                        level: InfoLevel::Notice,
                        text: review.clone(),
                    }),
                )]
            }
            Item::Other => Vec::new(),
            tool => match (cards::card(tool), known) {
                (Some(card), Some(_)) => vec![Update::Tool {
                    key,
                    patch: card.patch(at),
                }],
                (Some(card), None) => vec![put(key, at, EntryKind::ToolCall(card.call(at, true)))],
                (None, _) => Vec::new(),
            },
        }
    }

    fn item_ref(params: &Value) -> (Option<String>, Option<String>) {
        let delta: ItemDelta = read(params);
        let key = delta
            .turn_id
            .zip(delta.item_id)
            .map(|(turn, item)| item_key(&turn, &item));
        (key, delta.delta)
    }

    fn text_delta(&mut self, params: &Value, at: SystemTime) -> Vec<Update> {
        let (Some(key), Some(delta)) = Self::item_ref(params) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if !self.open.contains_key(&key) {
            self.open.insert(key.clone(), Open::Text);
            out.push(put(
                key.clone(),
                at,
                EntryKind::AgentMessage(AgentMessage {
                    markdown: Default::default(),
                    streaming: true,
                }),
            ));
        }
        out.push(Update::Append { key, text: delta });
        out
    }

    fn thought_delta(&mut self, params: &Value, summary: bool, at: SystemTime) -> Vec<Update> {
        let (Some(key), Some(delta)) = Self::item_ref(params) else {
            return Vec::new();
        };
        let thought = |text: &str| {
            EntryKind::Thought(Thought {
                text: text.into(),
                streaming: true,
                ..Thought::default()
            })
        };
        let open = self.open.entry(key.clone()).or_insert_with(|| Open::Thought {
            summary: false,
            raw: false,
            parts: 0,
        });
        let Open::Thought {
            summary: has_summary,
            raw,
            ..
        } = open
        else {
            return Vec::new();
        };
        match (summary, *has_summary, *raw) {
            (true, false, true) => {
                *has_summary = true;
                vec![put(key, at, thought(&delta))]
            }
            (true, _, _) | (false, false, _) => {
                let first = !*has_summary && !*raw;
                *has_summary |= summary;
                *raw |= !summary;
                let mut out = Vec::new();
                if first {
                    out.push(put(key.clone(), at, thought("")));
                }
                out.push(Update::Append { key, text: delta });
                out
            }
            (false, true, _) => Vec::new(),
        }
    }

    fn thought_part(&mut self, params: &Value) -> Vec<Update> {
        let (Some(key), _) = Self::item_ref(params) else {
            return Vec::new();
        };
        match self.open.get_mut(&key) {
            Some(Open::Thought { parts, .. }) => {
                *parts += 1;
                if *parts > 1 {
                    return vec![Update::Append {
                        key,
                        text: "\n\n".into(),
                    }];
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn output_delta(&mut self, params: &Value) -> Vec<Update> {
        let (Some(key), Some(delta)) = Self::item_ref(params) else {
            return Vec::new();
        };
        let Some(Open::Tool { output }) = self.open.get_mut(&key) else {
            return Vec::new();
        };
        output.push(&delta);
        output.keep_last(ide_thread::STREAMED_OUTPUT);
        let patch = ToolPatch {
            appended: Some(delta),
            ..ToolPatch::default()
        };
        vec![Update::Tool { key, patch }]
    }

    fn patch_updated(&mut self, params: &Value) -> Vec<Update> {
        let Some(key) = Self::item_ref(params).0.filter(|k| self.open.contains_key(k)) else {
            return Vec::new();
        };
        let changes = read::<PatchNotification>(params).changes;
        let card = cards::file_change(&changes, "inProgress");
        let patch = ToolPatch {
            title: Some(card.title),
            view: Some(card.view),
            output: card.output,
            input: Some(card.input),
            ..ToolPatch::default()
        };
        vec![Update::Tool { key, patch }]
    }

    fn plan(&mut self, params: &Value, at: SystemTime) -> Vec<Update> {
        let plan: PlanNotification = read(params);
        let list = todos(&plan.plan);
        let key = format!("plan:{}", plan.turn_id.unwrap_or_default());
        vec![Update::Todos(list.clone()), put(key, at, EntryKind::Todos(list))]
    }

    fn error_notification(&mut self, params: &Value, at: SystemTime) -> Vec<Update> {
        let note: ErrorNotification = read(params);
        let message = note.error.text();
        if note.will_retry {
            let key = format!("retry:{}", note.turn_id.unwrap_or_default());
            let notice = Notice::Info {
                level: InfoLevel::Warning,
                text: message,
            };
            return vec![put(key, at, EntryKind::Notice(notice))];
        }
        self.failed = true;
        self.error(note.error.kind(), message, at)
    }

    fn rerouted(&mut self, params: &Value, caps: &mut Capabilities, at: SystemTime) -> (Vec<Update>, bool) {
        let named: Named = read(params);
        let Some(to) = named.to_model else {
            return (Vec::new(), false);
        };
        caps.model = Some(to.clone());
        let from = named.from_model.unwrap_or_default();
        let notice = self.notice(InfoLevel::Notice, format!("{from} → {to}"), at);
        (vec![Update::Model(to), notice], true)
    }

    fn warning(&mut self, params: &Value, level: InfoLevel, at: SystemTime) -> Vec<Update> {
        let named: Named = read(params);
        let Some(message) = named.message.or(named.summary) else {
            return Vec::new();
        };
        let text = with_details(&message, named.details.as_deref());
        vec![self.notice(level, text, at)]
    }
}

/// The account after `account/updated`, which names only how Codex is signed in and the plan.
fn account_updated(params: &Value, caps: &mut Capabilities) -> Vec<Update> {
    let email = match &caps.account {
        Some(Account::ChatGpt { email, .. }) => email.clone(),
        _ => None,
    };
    let named: Named = read(params);
    caps.account = match named.auth_mode.as_deref() {
        None => None,
        Some("apikey") => Some(Account::ApiKey),
        Some("chatgpt" | "chatgptAuthTokens") => Some(Account::ChatGpt {
            email,
            plan: named.plan_type.unwrap_or_default(),
        }),
        Some(other) => Some(Account::Provider(other.to_string())),
    };
    vec![usage::subscription(caps)]
}

#[cfg(test)]
mod tests;
