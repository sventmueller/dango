//! The subagents a thread started and the work it keeps running in the background.

use std::time::{Duration, SystemTime};

use ide_core::json::{As, Maybe, Millis, Time};
use ide_core::unknown::readable_value;
use serde::{Deserialize, Deserializer, Serialize};

/// Where a subagent or background task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Not yet running.
    Pending,
    Running,
    Paused,
    Completed,
    Failed,
    /// Stopped before it finished.
    Stopped,
}

/// Reads a status; a task in one this version does not know has not ended.
fn running_unless_known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TaskStatus, D::Error> {
    readable_value(deserializer).map(|status| status.unwrap_or(TaskStatus::Running))
}

fn other_unless_known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BackgroundKind, D::Error> {
    readable_value(deserializer).map(|kind| kind.unwrap_or_else(|| BackgroundKind::Other(String::new())))
}

impl TaskStatus {
    /// Whether it has ended.
    pub fn is_final(self) -> bool {
        matches!(self, TaskStatus::Completed | TaskStatus::Failed | TaskStatus::Stopped)
    }
}

/// An agent the thread's agent started for part of the work, with a timeline of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subagent {
    /// The tool call that started it, or its task id when no call is known; its lane is named after this.
    pub key: String,
    /// The agent's task id for it, which stopping it names.
    #[serde(rename = "task", alias = "task_id")]
    pub task_id: Option<String>,
    pub agent_type: Option<String>,
    /// What it is to do, in a few words.
    pub description: String,
    #[serde(deserialize_with = "running_unless_known")]
    pub status: TaskStatus,
    #[serde(rename = "started_ms", alias = "started", with = "As::<Time>")]
    pub started: SystemTime,
    #[serde(rename = "ended_ms", alias = "ended", default, with = "As::<Maybe<Time>>")]
    pub ended: Option<SystemTime>,
    /// How long it has run, as the agent last reported.
    #[serde(rename = "elapsed_ms", alias = "elapsed", with = "As::<Millis>")]
    pub elapsed: Duration,
    pub tokens: u64,
    pub tool_uses: u64,
    pub last_tool: Option<String>,
    /// The agent's one-line summary of its progress.
    pub summary: Option<String>,
    /// Whether it can be stopped on its own.
    pub cancellable: bool,
    pub backgrounded: bool,
    /// The key of the subagent that started it.
    pub parent: Option<String>,
}

/// The sort of work a background item does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    Shell,
    /// A command watched for output.
    Monitor,
    Subagent,
    Workflow,
    /// Something else, by the agent's name for it.
    Other(String),
}

/// How many bytes of output streamed into a tool call or a background item stay, its end.
pub const STREAMED_OUTPUT: usize = 512 * 1024;

/// The latest output of a background item, as far as the app has it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OutputTail {
    /// The file the agent writes the whole output to.
    pub path: Option<String>,
    /// The end of the output as last fetched.
    pub text: Option<crate::Text>,
    /// The size of the whole output in bytes.
    pub total_bytes: Option<u64>,
    /// Whether `text` holds only the end of it.
    pub truncated: bool,
}

/// Work the agent keeps running beside its turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundItem {
    /// The agent's task id.
    #[serde(rename = "task", alias = "id")]
    pub id: String,
    #[serde(deserialize_with = "other_unless_known")]
    pub kind: BackgroundKind,
    /// What the user reads.
    pub label: String,
    #[serde(deserialize_with = "running_unless_known")]
    pub status: TaskStatus,
    /// When it started, when known.
    #[serde(rename = "started_ms", alias = "started", default, with = "As::<Maybe<Time>>")]
    pub started: Option<SystemTime>,
    /// When it ended, when known.
    #[serde(rename = "ended_ms", alias = "ended", default, with = "As::<Maybe<Time>>")]
    pub ended: Option<SystemTime>,
    /// The tool call that started it.
    pub tool_call: Option<String>,
    /// The task id of the subagent that started it.
    pub parent: Option<String>,
    /// Its latest output.
    pub output: OutputTail,
    /// Whether it was moved to or started in the background.
    #[serde(rename = "backgrounded", alias = "is_backgrounded")]
    pub is_backgrounded: bool,
    /// Whether it is housekeeping that activity indicators leave out.
    pub ambient: bool,
}
