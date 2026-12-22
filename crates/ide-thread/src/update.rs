//! The changes an agent connection makes to a thread, and what the UI learns from each.

use std::time::{Duration, SystemTime};

use crate::actor::Actor;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{
    Activity, BackgroundItem, ContextBreakdown, EntryId, EntryKind, Lane, ModelCost, OutputTail, Picture, RateLimit,
    RequestState, Status, TaskStatus, Todo, ToolOutput, ToolStatus, ToolView, TurnUsage,
};

/// One change to a thread; entries are addressed by the key the connection gave them.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// The agent's own id for the conversation, which resuming names.
    Session(String),
    Title(String),
    /// Whether the agent works, waits or rests.
    Status(Status),
    /// What the agent is busy with beyond its turn.
    Activity(Option<Activity>),
    /// The agent's mode, such as its permission mode.
    Mode(String),
    Model(String),
    Effort(Option<String>),
    /// New totals for tokens, cost or context.
    Usage(UsagePatch),
    /// The state of one usage window; replaces the window of the same name.
    RateLimit(RateLimit),
    /// The agent's current to-do list.
    Todos(Vec<Todo>),
    /// Adds an entry to `lane`, or replaces the content of the entry that already has `key`.
    Put {
        lane: Lane,
        /// The connection's name for the entry, for later updates.
        key: Option<String>,
        at: SystemTime,
        entry: EntryKind,
    },
    /// Appends streamed text to the agent message or thought with `key`.
    Append {
        key: String,
        text: String,
    },
    /// Ends the streaming of the agent message or thought with `key`.
    Finish {
        key: String,
        /// The complete text, which replaces what was streamed.
        text: Option<String>,
        /// When it ended, for a thought's duration.
        at: SystemTime,
    },
    /// Changes the tool call with `key`.
    Tool {
        key: String,
        patch: ToolPatch,
    },
    /// Changes the state of the permission request, question or plan approval with `key`.
    Resolve {
        key: String,
        state: RequestState,
    },
    /// Names who answered the request the agent calls `request` (E485).
    AnsweredBy {
        request: String,
        actor: Actor,
    },
    /// Attaches the agent's request id to the question or plan approval with `key`, which then waits for the user.
    Ask {
        key: String,
        /// The agent's id for the request.
        request_id: String,
    },
    /// Withdraws the questions and plans the agent showed but never asked with its own id, in `lane` or, for None,
    /// in every lane: what the agent leaves unasked when its turn, process or history ends waits for nothing (E282).
    WithdrawPreviews {
        /// The timeline, or None for all.
        lane: Option<Lane>,
    },
    /// Records which frames of the agent's conversation the entry with `key` stands for: `uuid` replaces the last
    /// one, `follows` is kept from the first time it is given.
    Chain {
        key: String,
        /// The agent's id for the entry's latest frame.
        uuid: String,
        /// The agent's id for the frame before the entry's first one.
        follows: Option<String>,
    },
    /// Removes the entry with `key`, such as a reply the agent took back.
    Remove {
        key: String,
    },
    /// Adds a subagent or changes the one with the patch's key.
    Subagent(SubagentPatch),
    /// The complete set of background items that run; known items not in it have ended and stay as such.
    Background(Vec<BackgroundItem>),
    /// Changes one background item, if it is there.
    BackgroundItem(BackgroundPatch),
    /// Starts the conversation afresh: entries, subagents, background items, to-dos and usage are cleared.
    Clear,
}

/// New values for some usage fields; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsagePatch {
    /// Input tokens so far.
    pub input_tokens: Option<u64>,
    /// Output tokens so far.
    pub output_tokens: Option<u64>,
    /// Input tokens read from the prompt cache.
    pub cache_read_tokens: Option<u64>,
    /// Input tokens written to the prompt cache.
    pub cache_write_tokens: Option<u64>,
    /// The cost so far, in US dollars.
    pub cost_usd: Option<f64>,
    /// The cumulative cost in the agent's original currency or unit.
    pub reported_cost: Option<crate::ReportedCost>,
    /// The latest agent token report, without inferring its scope.
    pub reported_tokens: Option<crate::TokenReport>,
    /// Tokens the context window holds now.
    pub context_used: Option<u64>,
    /// Tokens the context window can hold.
    pub context_size: Option<u64>,
    /// A turn that finished; the thread fills in its user message when the patch leaves it out.
    pub turn: Option<TurnUsage>,
    /// The session's totals by model.
    pub models: Option<Vec<ModelCost>>,
    /// A new breakdown of the context window.
    pub breakdown: Option<ContextBreakdown>,
    /// Whether the agent runs on a subscription rather than an API key.
    pub subscription: Option<bool>,
}

/// New values for some fields of a tool call; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolPatch {
    /// The complete input.
    pub input: Option<Value>,
    /// The card's head.
    pub title: Option<String>,
    /// The input field by field.
    pub view: Option<ToolView>,
    pub status: Option<ToolStatus>,
    pub output: Option<ToolOutput>,
    /// The pictures it returned.
    pub pictures: Option<Vec<Picture>>,
    /// Output that came after what is known, added to the end of what the command wrote, which keeps its last
    /// [`STREAMED_OUTPUT`](crate::STREAMED_OUTPUT) bytes.
    pub appended: Option<String>,
    /// When it began to run; kept once set.
    pub started: Option<SystemTime>,
    /// When it finished; also sets the elapsed time from the start.
    pub ended: Option<SystemTime>,
    pub elapsed: Option<Duration>,
    /// The number of results of a search.
    pub results: Option<u64>,
    /// The summary of the group of calls it belongs to.
    pub summary: Option<String>,
    /// The background task it became.
    pub background_task: Option<String>,
}

/// New values for some fields of a subagent; `None` leaves a field as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentPatch {
    /// The subagent's key: the tool call that started it, or its task id.
    pub key: String,
    /// When it started; used when the subagent is new.
    pub at: SystemTime,
    /// The agent's task id for it.
    pub task_id: Option<String>,
    pub agent_type: Option<String>,
    /// What it is to do.
    pub description: Option<String>,
    pub status: Option<TaskStatus>,
    pub ended: Option<SystemTime>,
    pub elapsed: Option<Duration>,
    pub tokens: Option<u64>,
    pub tool_uses: Option<u64>,
    pub last_tool: Option<String>,
    pub summary: Option<String>,
    /// Whether it can be stopped on its own.
    pub cancellable: Option<bool>,
    pub backgrounded: Option<bool>,
    /// The key of the subagent that started it.
    pub parent: Option<String>,
}

impl SubagentPatch {
    /// A patch that changes nothing but names the subagent.
    pub fn new(key: impl Into<String>, at: SystemTime) -> SubagentPatch {
        SubagentPatch {
            key: key.into(),
            at,
            task_id: None,
            agent_type: None,
            description: None,
            status: None,
            ended: None,
            elapsed: None,
            tokens: None,
            tool_uses: None,
            last_tool: None,
            summary: None,
            cancellable: None,
            backgrounded: None,
            parent: None,
        }
    }
}

/// New values for some fields of a background item; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BackgroundPatch {
    /// The item's task id.
    pub id: String,
    pub status: Option<TaskStatus>,
    pub ended: Option<SystemTime>,
    /// Its latest output; fields that are `None` keep what was known.
    pub output: Option<OutputTail>,
    /// Output that came after what is known, added to the end of its text, which keeps its last
    /// [`STREAMED_OUTPUT`](crate::STREAMED_OUTPUT) bytes.
    pub appended: Option<String>,
    pub is_backgrounded: Option<bool>,
}

/// What an update changed, for the UI to redraw just that.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// A field of the thread's head changed.
    Header(Field),
    /// Tokens, cost, context or limits changed.
    Usage,
    /// The to-do list changed.
    Todos,
    /// An entry was added at `index` of `lane`.
    Inserted {
        lane: Lane,
        #[serde(rename = "entry")]
        id: EntryId,
        /// Its position in the timeline.
        index: usize,
    },
    /// An entry changed in place.
    Updated {
        lane: Lane,
        #[serde(rename = "entry")]
        id: EntryId,
    },
    Removed {
        lane: Lane,
        #[serde(rename = "entry")]
        id: EntryId,
    },
    /// The subagent with this key was added or changed.
    Subagent(String),
    /// The background items changed.
    Background,
    /// Only the output of a background item changed.
    BackgroundOutput,
    Cleared,
}

/// Reads changes another process sent; one this version cannot read stands for everything, so what it touched is read
/// anew with the whole thread.
pub fn known_changes<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Change>, D::Error> {
    let changes = Vec::<Value>::deserialize(deserializer)?;
    let known: Result<Vec<Change>, _> = changes.into_iter().map(serde_json::from_value).collect();
    Ok(known.unwrap_or_else(|_| vec![Change::Cleared]))
}

/// A field of the thread's head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// The agent's own id for the conversation.
    #[serde(rename = "conversation")]
    Session,
    Title,
    Status,
    /// The activity beyond the turn.
    Activity,
    Mode,
    Model,
    Effort,
}
