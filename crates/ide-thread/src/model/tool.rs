//! The agent's tool calls, what they show, and its to-do list.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The sort of work a tool does, as ACP names it, for the card's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// Reads files.
    Read,
    /// Changes files.
    Edit,
    /// Deletes files.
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
    /// Changes the agent's mode.
    SwitchMode,
    /// A tool of an MCP server.
    Mcp,
    /// Anything else.
    Other,
}

/// Where a tool call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    /// Its input is still arriving or it waits for permission.
    Pending,
    /// It runs.
    InProgress,
    /// It finished.
    Completed,
    /// It failed or was refused.
    Failed,
}

/// A tool the agent calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The agent's id for the call.
    pub call_id: String,
    /// The tool's name as the agent knows it.
    pub name: String,
    /// The sort of work it does.
    pub kind: ToolKind,
    /// What the card's head reads.
    pub title: String,
    /// Where it stands.
    pub status: ToolStatus,
    /// The input exactly as the agent sent it.
    pub input: Value,
    /// The input as far as the card shows it field by field.
    pub view: ToolView,
    /// What it returned.
    pub output: Option<ToolOutput>,
    /// When it began to run.
    pub started: Option<SystemTime>,
    /// When it finished.
    pub ended: Option<SystemTime>,
    /// How long it ran, as the agent last reported or as measured at its end.
    pub elapsed: Option<Duration>,
    /// The tool call that started the subagent this call belongs to.
    pub parent: Option<String>,
    /// A one-line summary of the group of calls this one belongs to.
    pub(crate) summary: Option<String>,
    /// The background task it became, when it runs in the background.
    pub background_task: Option<String>,
    /// How many lines of the output were dropped once the call ended.
    pub(crate) left_out: usize,
    /// How many added and removed lines of a diff output were dropped once the call ended.
    pub(crate) changes_left_out: (usize, usize),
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
        if !matches!(self.view, ToolView::Mcp { .. } | ToolView::Other) {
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
                None => false,
            }
    }

    fn has_ended(&self) -> bool {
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
            None => None,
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
#[serde(rename_all = "snake_case")]
pub enum ToolView {
    /// A shell command.
    Command {
        /// The command line.
        command: String,
        /// What the agent says it does.
        description: Option<String>,
        /// Whether it runs in the background.
        background: bool,
        /// How long it may run.
        timeout: Option<Duration>,
    },
    /// Reading a file.
    Read {
        /// The file.
        path: String,
        /// The first line read, counted from 1.
        offset: Option<u64>,
        /// How many lines are read.
        limit: Option<u64>,
    },
    /// Replacing text in a file.
    Edit {
        /// The file.
        path: String,
        /// The replacements, in order.
        edits: Vec<TextEdit>,
    },
    /// Writing a whole file.
    Write {
        /// The file.
        path: String,
        /// Its new content.
        content: String,
    },
    /// Searching files by content or name.
    Search {
        /// The pattern.
        pattern: String,
        /// Where it searches.
        path: Option<String>,
        /// Which files it looks at.
        glob: Option<String>,
        /// How many results it found, once it has.
        results: Option<u64>,
    },
    /// Reading a web page.
    Fetch {
        /// The page.
        url: String,
        /// What the agent wants to know from it.
        prompt: Option<String>,
    },
    /// Searching the web.
    WebSearch {
        /// The query.
        query: String,
    },
    /// A tool of an MCP server.
    Mcp {
        /// The server.
        server: String,
        /// The tool.
        tool: String,
    },
    /// Starting a subagent.
    Agent {
        /// What it is to do, in a few words.
        description: String,
        /// Which sort of agent it is.
        agent_type: Option<String>,
        /// Its instructions.
        prompt: String,
        /// Whether it runs in the background.
        background: bool,
    },
    /// No view beyond the raw input.
    Other,
}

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

/// One replacement in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    /// The text replaced.
    pub old: String,
    /// The text put in its place.
    pub new: String,
    /// Whether every occurrence is replaced.
    pub replace_all: bool,
}

/// What a tool returned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOutput {
    /// Text.
    Text(String),
    /// What a command wrote.
    Terminal {
        /// Its standard output.
        stdout: crate::Text,
        /// Its standard error.
        stderr: String,
        /// Whether it was stopped before it finished.
        interrupted: bool,
    },
    /// The change made to a file.
    Diff {
        /// The file.
        path: String,
        /// The changed regions.
        hunks: Vec<Hunk>,
    },
}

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
    /// What is to be done.
    pub content: String,
    /// The same in the present continuous, shown while it is in progress.
    pub active_form: Option<String>,
    /// Where it stands.
    pub status: TodoStatus,
}

/// Where a to-do stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    /// Not begun.
    Pending,
    /// Being worked on.
    InProgress,
    /// Done.
    Completed,
}
