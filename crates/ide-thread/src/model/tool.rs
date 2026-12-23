//! The agent's tool calls, what they show, and its to-do list.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ide_core::json::{As, LineCounts, Maybe, Millis, Time};
use ide_core::unknown::{Unknown, keeps_unknown};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Picture;

/// The sort of work a tool does, as ACP names it, for the card's icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ToolKind {
    Read,
    /// Changes files.
    Edit,
    Delete,
    /// Moves or renames files.
    Move,
    /// Searches files or tools.
    Search,
    /// Runs a command.
    Execute,
    /// Plans or delegates.
    Think,
    /// Reads from the web.
    Fetch,
    SwitchMode,
    /// A tool of an MCP server.
    Mcp,
    Other,
    /// A sort a newer version added.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(ToolKind);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ToolStatus {
    /// Its input is still arriving or it waits for permission.
    Pending,
    InProgress,
    Completed,
    /// It failed or was refused.
    Failed,
    /// A status a newer version added; the call has not ended, as far as this one can tell.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(ToolStatus);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The agent's id for the call.
    #[serde(rename = "tool_call", alias = "call_id")]
    pub call_id: String,
    /// The tool's name as the agent knows it.
    pub name: String,
    pub kind: ToolKind,
    /// What the card's head reads.
    pub title: String,
    pub status: ToolStatus,
    /// The input exactly as the agent sent it.
    pub input: Value,
    /// The input as far as the card shows it field by field.
    pub view: ToolView,
    pub output: Option<ToolOutput>,
    #[serde(default, skip_serializing_if = "no_pictures")]
    pub(crate) pictures: Arc<[Picture]>,
    /// When it began to run.
    #[serde(rename = "started_ms", alias = "started", default, with = "As::<Maybe<Time>>")]
    pub started: Option<SystemTime>,
    #[serde(rename = "ended_ms", alias = "ended", default, with = "As::<Maybe<Time>>")]
    pub ended: Option<SystemTime>,
    /// How long it ran, as the agent last reported or as measured at its end.
    #[serde(rename = "elapsed_ms", alias = "elapsed", default, with = "As::<Maybe<Millis>>")]
    pub elapsed: Option<Duration>,
    /// The tool call that started the subagent this call belongs to.
    pub parent: Option<String>,
    /// A one-line summary of the group of calls this one belongs to.
    pub(crate) summary: Option<String>,
    /// The background task it became, when it runs in the background.
    pub background_task: Option<String>,
    /// How many lines of the output were dropped once the call ended.
    #[serde(rename = "lines_left_out", alias = "left_out", default)]
    pub(crate) left_out: usize,
    /// How many added and removed lines of a diff output were dropped once the call ended.
    #[serde(default, with = "As::<LineCounts>")]
    pub(crate) changes_left_out: (usize, usize),
}

fn no_pictures(pictures: &Arc<[Picture]>) -> bool {
    pictures.is_empty()
}

/// How many lines of a tool's text output stay once the call has ended; no card shows more.
pub const OUTPUT_LINES: usize = 400;
/// How many characters of one output line stay once the call has ended.
pub const OUTPUT_LINE: usize = 400;
/// How many lines of a tool's output stay once the call is among the older entries of its timeline; a closed card
/// shows fewer, and the count of the lines that went stays.
pub(crate) const OLD_OUTPUT_LINES: usize = 20;
/// How many characters of one such line stay.
pub(crate) const OLD_OUTPUT_LINE: usize = 200;

impl ToolCall {
    /// The pictures it returned, the oldest calls' dropped once a thread holds too many bytes of them.
    pub fn pictures(&self) -> &[Picture] {
        &self.pictures
    }

    /// Has it return `pictures`, of which a call keeps the first few.
    pub fn set_pictures(&mut self, pictures: Vec<Picture>) {
        self.pictures = crate::model::kept_pictures(pictures);
    }

    /// A call that has just been announced.
    pub fn new(call_id: impl Into<String>, name: impl Into<String>, kind: ToolKind) -> ToolCall {
        let name = name.into();
        ToolCall {
            call_id: call_id.into(),
            title: name.clone(),
            name,
            kind,
            status: ToolStatus::Pending,
            input: Value::Null,
            view: ToolView::Other,
            output: None,
            pictures: Arc::default(),
            started: None,
            ended: None,
            elapsed: None,
            parent: None,
            summary: None,
            background_task: None,
            left_out: 0,
            changes_left_out: (0, 0),
        }
    }

    /// How many lines of the output were dropped once the call ended, beyond those `output` still holds.
    pub fn lines_left_out(&self) -> usize {
        self.left_out
    }

    /// How many added and removed lines of a diff output were dropped once the call ended, beyond those it still
    /// holds.
    pub fn changes_left_out(&self) -> (usize, usize) {
        self.changes_left_out
    }

    /// Once the call has ended, drops what no card shows: the raw input where the view has its fields, the
    /// proposed change once the diff is there, and text output and diff lines beyond `OUTPUT_LINES`. A subagent's
    /// report stays whole.
    pub(crate) fn settle(&mut self) {
        if !self.has_ended() {
            return;
        }
        if !matches!(self.view, ToolView::Mcp { .. } | ToolView::Other | ToolView::Unknown(_)) {
            self.input = Value::Null;
        }
        if matches!(self.output, Some(ToolOutput::Diff { .. })) {
            match &mut self.view {
                ToolView::Edit { edits, .. } => *edits = Vec::new(),
                ToolView::Write { content, .. } => *content = String::new(),
                _ => {}
            }
        }
        self.cut_output(OUTPUT_LINES, OUTPUT_LINE);
    }

    /// Once the call is among the older entries of its timeline, cuts its output further, to `OLD_OUTPUT_LINES`
    /// lines of at most `OLD_OUTPUT_LINE` characters, counting what went as `settle` does; whether that changed it.
    /// A call that runs and a subagent's report stay as they are.
    pub(crate) fn compact(&mut self) -> bool {
        self.has_ended() && self.cut_output(OLD_OUTPUT_LINES, OLD_OUTPUT_LINE)
    }

    /// Whether `compact` would cut anything; it tells without copying the call.
    pub(crate) fn would_compact(&self) -> bool {
        let (lines, chars) = (OLD_OUTPUT_LINES, OLD_OUTPUT_LINE);
        self.has_ended()
            && !matches!(self.view, ToolView::Agent { .. })
            && match &self.output {
                Some(ToolOutput::Text(text)) => !fits(text, lines, chars),
                Some(ToolOutput::Terminal { stdout, stderr, .. }) => {
                    !fits(stdout, lines, chars) || !fits(stderr, lines, chars)
                }
                Some(ToolOutput::Diff { hunks, .. }) => {
                    hunks.iter().map(|hunk| hunk.lines.len()).sum::<usize>() + hunks.len().saturating_sub(1) > lines
                }
                Some(ToolOutput::Unknown(_)) | None => false,
            }
    }

    pub(crate) fn has_ended(&self) -> bool {
        matches!(self.status, ToolStatus::Completed | ToolStatus::Failed)
    }

    /// Cuts the output to its first `lines` lines of at most `chars` characters, but not a subagent's report, and
    /// counts the lines that went; whether it cut anything.
    fn cut_output(&mut self, lines: usize, chars: usize) -> bool {
        if matches!(self.view, ToolView::Agent { .. }) {
            return false;
        }
        let cut = match &mut self.output {
            Some(ToolOutput::Text(text)) => cut(text, lines, chars),
            Some(ToolOutput::Terminal { stdout, stderr, .. }) => {
                match (cut_text(stdout, lines, chars), cut(stderr, lines, chars)) {
                    (None, None) => None,
                    (out, err) => Some(out.unwrap_or(0) + err.unwrap_or(0)),
                }
            }
            Some(ToolOutput::Diff { hunks, .. }) => {
                let (dropped, added, removed) = cut_hunks(hunks, lines);
                self.changes_left_out.0 += added;
                self.changes_left_out.1 += removed;
                (dropped > 0).then_some(dropped)
            }
            Some(ToolOutput::Unknown(_)) | None => None,
        };
        self.left_out += cut.unwrap_or(0);
        cut.is_some()
    }
}

/// Cuts `hunks` to their first `room` lines, counting the one a card shows between two hunks; returns how many lines
/// were dropped, separators included, and how many of them added and removed lines.
fn cut_hunks(hunks: &mut Vec<Hunk>, mut room: usize) -> (usize, usize, usize) {
    let (mut lines, mut added, mut removed) = (0, 0, 0);
    let mut lines_of_separators = 0;
    let mut first = true;
    let mut count = |dropped: &[String]| {
        lines += dropped.len();
        added += dropped.iter().filter(|line| line.starts_with('+')).count();
        removed += dropped.iter().filter(|line| line.starts_with('-')).count();
    };
    hunks.retain_mut(|hunk| {
        let separator = usize::from(!std::mem::take(&mut first));
        if room <= separator {
            count(&hunk.lines);
            lines_of_separators += separator;
            return false;
        }
        room -= separator;
        let kept = hunk.lines.len().min(room);
        room -= kept;
        if kept < hunk.lines.len() {
            count(&hunk.lines[kept..]);
            hunk.lines.truncate(kept);
            hunk.lines.shrink_to_fit();
        }
        true
    });
    (lines + lines_of_separators, added, removed)
}

/// Cuts `text` to its first `lines` lines of at most `chars` characters, a cut line ending in `…`; how many lines
/// were dropped, `None` where it fits.
fn cut(text: &mut String, lines: usize, chars: usize) -> Option<usize> {
    let (kept, dropped) = cut_str(text, lines, chars)?;
    *text = kept;
    Some(dropped)
}

/// `cut` for a text that streamed in.
fn cut_text(text: &mut crate::Text, lines: usize, chars: usize) -> Option<usize> {
    let (kept, dropped) = cut_str(text, lines, chars)?;
    *text = kept.into();
    Some(dropped)
}

/// `text` cut to its first `lines` lines, each cut too where longer than `chars`, and how many lines went; `None`
/// where it fits.
fn cut_str(text: &str, lines: usize, chars: usize) -> Option<(String, usize)> {
    if fits(text, lines, chars) {
        return None;
    }
    let long_line = |line: &str| line.chars().nth(chars).is_some();
    let total = text.lines().count();
    let mut kept = String::new();
    for (n, line) in text.lines().take(lines).enumerate() {
        if n > 0 {
            kept.push('\n');
        }
        if long_line(line) {
            kept.extend(line.chars().take(chars));
            kept.push('…');
        } else {
            kept.push_str(line);
        }
    }
    kept.shrink_to_fit();
    Some((kept, total.saturating_sub(lines)))
}

/// Whether `text` has at most `lines` lines of at most `chars` characters.
fn fits(text: &str, lines: usize, chars: usize) -> bool {
    text.lines().count() <= lines && !text.lines().any(|line| line.chars().nth(chars).is_some())
}

/// The input of a tool call field by field, for the tools whose cards show more than the raw input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ToolView {
    /// A shell command.
    Command {
        command: String,
        /// What the agent says it does.
        description: Option<String>,
        background: bool,
        #[serde(rename = "timeout_ms", alias = "timeout", default, with = "As::<Maybe<Millis>>")]
        timeout: Option<Duration>,
    },
    Read {
        path: String,
        /// The first line read, counted from 1.
        offset: Option<u64>,
        /// How many lines are read.
        limit: Option<u64>,
    },
    /// Replacing text in a file.
    Edit {
        path: String,
        /// The replacements, in order.
        edits: Vec<TextEdit>,
    },
    /// Writing a whole file.
    Write {
        path: String,
        content: String,
    },
    /// Searching files by content or name.
    Search {
        pattern: String,
        /// Where it searches.
        path: Option<String>,
        /// Which files it looks at.
        glob: Option<String>,
        /// How many results it found, once it has.
        results: Option<u64>,
    },
    Fetch {
        url: String,
        /// What the agent wants to know from it.
        prompt: Option<String>,
    },
    WebSearch {
        query: String,
    },
    Mcp {
        server: String,
        tool: String,
    },
    /// Starting a subagent.
    Agent {
        /// What it is to do, in a few words.
        description: String,
        agent_type: Option<String>,
        prompt: String,
        background: bool,
    },
    /// No view beyond the raw input.
    Other,
    /// A view a newer version added; the raw input stands for it.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(ToolView);

impl ToolView {
    /// The first and last line a read covers, counted from 1, when it does not read the whole file.
    pub fn line_range(&self) -> Option<(u64, Option<u64>)> {
        match self {
            ToolView::Read { offset, limit, .. } if offset.is_some() || limit.is_some() => {
                let first = offset.unwrap_or(1).max(1);
                Some((first, limit.map(|n| first + n.saturating_sub(1))))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub old: String,
    pub new: String,
    pub replace_all: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ToolOutput {
    Text(String),
    /// What a command wrote.
    Terminal {
        stdout: crate::Text,
        stderr: String,
        /// Whether it was stopped before it finished.
        interrupted: bool,
    },
    /// The change made to a file.
    Diff {
        path: String,
        hunks: Vec<Hunk>,
    },
    /// An output of a kind a newer version added.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(ToolOutput);

/// One changed region of a file in unified-diff form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    /// The first line before the change, counted from 1.
    pub old_start: u64,
    /// How many lines it covered before.
    pub old_lines: u64,
    /// The first line after the change, counted from 1.
    pub new_start: u64,
    /// How many lines it covers after.
    pub new_lines: u64,
    /// The lines, each starting with ` `, `-` or `+`.
    pub lines: Vec<String>,
}

/// One item of the agent's to-do list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub content: String,
    /// The same in the present continuous, shown while it is in progress.
    pub active_form: Option<String>,
    pub status: TodoStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
    /// A status a newer version added.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(TodoStatus);
