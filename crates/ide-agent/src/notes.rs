//! What the agent tells the user, as values the app words in the interface language (E41): the notices it puts into
//! the thread, what a tool call's card says where the model's text is not meant for the user, why a call asks, and
//! what a stored rule allows. Text a provider, the system or a library wrote comes along word for word as a detail.
//! The model reads its own English text of each, which the user never sees.

use serde::{Deserialize, Serialize};

use crate::chat::ProviderError;
use crate::policy::{Grant, Reason, Refusal, Rule, Widen};
use crate::workspace::Severity;

/// A notice the agent puts into the thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The answer reached its length limit.
    LengthLimit,
    /// The model declined to answer; the provider's category, where it names one.
    Refused(Option<String>),
    /// The provider handed the answer from one model to another after the first declined it.
    Fallback {
        /// The model that declined.
        from: String,
        /// The model that continues.
        to: String,
    },
    /// A request to the provider failed for good.
    Failed(ProviderError),
    /// Compacting the conversation failed; the turn goes on with the conversation as it was.
    CompactionFailed(ProviderError),
    /// There was nothing to compact yet.
    NothingToCompact,
    /// The attached file with this path, as the user reads it, could not be read as text.
    Unreadable(String),
    /// An error in the agent itself, such as a panic, ended what it was doing.
    Crashed,
}

/// What a tool call's card says: why the call failed or did not run, or what it found where the card words it. It is
/// kept with the call's result, so a resumed thread words it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolNote {
    /// The user cancelled the turn before the call ran.
    Cancelled,
    /// The model's input was not a JSON object.
    InvalidJson,
    /// The answer's length limit cut the call's input off, so nothing ran.
    CutOff,
    MissingField(String),
    /// There is no tool by this name.
    UnknownTool(String),
    Refused(Refusal),
    Declined,
    /// The turn was cancelled while the call waited for the user.
    Withdrawn,
    /// A file or folder could not be read or written.
    Io {
        /// The path as the user reads it.
        path: String,
        /// The system's words.
        detail: String,
    },
    /// The path names a folder where a file is needed.
    Folder(String),
    /// The file is too large to read.
    TooLarge {
        /// The path as the user reads it.
        path: String,
        bytes: u64,
    },
    Binary(String),
    /// The edit has no text to replace.
    EmptyEdit,
    /// The edit replaces a text with itself.
    NoChange,
    /// The text to replace is not in the file.
    NotFound(String),
    /// The text to replace occurs more than once.
    Ambiguous {
        /// The path as the user reads it.
        path: String,
        /// How often it occurs.
        count: usize,
    },
    /// The replacement overlaps the one at this place in the list, counted from 1.
    Overlap(usize),
    /// What went wrong with the replacement at this place in the edit's list, counted from 1.
    InEdit {
        edit: usize,
        note: Box<ToolNote>,
    },
    /// An editor holds unsaved changes to the file, which a write would lose.
    Unsaved(String),
    /// The file changed since the thread last read it.
    ChangedSinceRead(String),
    /// The address is not an http or https address.
    NotWeb(String),
    NoHost(String),
    NotText {
        url: String,
        /// The type its server gives it.
        kind: String,
    },
    Fetch(ProviderError),
    /// The search pattern or glob is not valid; the library's words.
    Pattern(String),
    /// The command did not start; the system's words.
    NotStarted(String),
    /// An item of the to-do list has a status the tool does not know.
    TodoStatus(String),
    Diagnostics(Vec<Problem>),
    /// The language servers report no problems.
    NoProblems,
    /// No language server reports on the project.
    NoLanguageServer,
    EmptyFile(String),
    /// The file ends before the line the call asked for.
    PastEnd {
        /// The path as the user reads it.
        path: String,
        lines: usize,
    },
    /// The symbol does not occur on the line the call named.
    NoSymbol {
        /// The path as the user reads it.
        path: String,
        line: u32,
        symbol: String,
    },
    /// The file changed after the language server answered, so its change was not applied.
    Stale(String),
    /// No code action of the last listing has this id.
    UnknownAction(u64),
    /// The language server's change reaches a file outside the project; nothing was applied.
    OutsideProject(String),
    /// The language server did not answer in time.
    NoAnswer,
    /// The language server or its change failed; their words.
    LanguageFailed(String),
}

/// A problem a language server reports, as the diagnostics card lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// The file as the user reads it.
    pub path: String,
    /// The line, counted from 1.
    pub line: u32,
    /// The column, counted from 1.
    pub column: u32,
    pub severity: Severity,
    /// What the server says, with its code and source.
    pub message: String,
}

impl ToolNote {
    /// What the model reads.
    pub(crate) fn for_model(&self) -> String {
        match self {
            ToolNote::Cancelled => "The user cancelled before this call ran.".into(),
            ToolNote::InvalidJson => "The input was not a valid JSON object.".into(),
            ToolNote::CutOff => "The answer reached its length limit before this call's input was complete; nothing \
                                 ran. Try again with a smaller input, such as several smaller edits."
                .into(),
            ToolNote::MissingField(name) => format!("the input lacks the field \"{name}\""),
            ToolNote::UnknownTool(name) => format!("there is no tool called {name}"),
            ToolNote::Refused(refusal) => format!("Refused: {}.", refusal.for_model()),
            ToolNote::Declined => "The user declined this call.".into(),
            ToolNote::Withdrawn => "The user cancelled.".into(),
            ToolNote::Io { path, detail } => format!("{path}: {detail}"),
            ToolNote::Folder(path) => format!("{path} is a folder; list it with glob"),
            ToolNote::TooLarge { path, bytes } => format!("{path} is too large to read ({bytes} bytes)"),
            ToolNote::Binary(path) => format!("{path} holds binary data"),
            ToolNote::EmptyEdit => "old_string is empty; use write_file to create a file".into(),
            ToolNote::NoChange => "old_string and new_string are the same".into(),
            ToolNote::NotFound(path) => {
                format!("old_string does not occur in {path}; read the file and copy the text exactly")
            }
            ToolNote::Ambiguous { path, count } => {
                format!("old_string occurs {count} times in {path}; include more surrounding text or set replace_all")
            }
            ToolNote::Overlap(other) => format!("it overlaps edit {other}; merge the two into one edit"),
            ToolNote::InEdit { edit, note } => format!("edit {edit}: {}; nothing was written", note.for_model()),
            ToolNote::Unsaved(path) => format!(
                "the user has unsaved changes to {path} open in the editor; nothing was written, ask the user to \
                 save or discard them first"
            ),
            ToolNote::ChangedSinceRead(path) => {
                format!("{path} changed on disk since you read it; nothing was written, read it again first")
            }
            ToolNote::NotWeb(url) => format!("{url} is not an http or https address"),
            ToolNote::NoHost(url) => format!("{url} names no host"),
            ToolNote::NotText { url, kind } => format!("{url} is {kind}, not text"),
            ToolNote::Fetch(error) => error.to_string(),
            ToolNote::Pattern(detail) => format!("invalid pattern: {detail}"),
            ToolNote::NotStarted(detail) => format!("the command did not start: {detail}"),
            ToolNote::TodoStatus(status) => format!("unknown to-do status {status:?}"),
            ToolNote::Diagnostics(problems) => problems
                .iter()
                .map(|p| {
                    let severity = match p.severity {
                        Severity::Error => "error",
                        Severity::Warning => "warning",
                        Severity::Info => "info",
                        Severity::Hint => "hint",
                    };
                    format!("{}:{}:{}: {severity}: {}", p.path, p.line, p.column, p.message)
                })
                .collect::<Vec<_>>()
                .join("\n"),
            ToolNote::NoProblems => "No problems reported.".into(),
            ToolNote::NoLanguageServer => "No language server reports on this project.".into(),
            ToolNote::EmptyFile(path) => format!("{path} is empty."),
            ToolNote::PastEnd { path, lines } => format!("{path} has only {lines} lines."),
            ToolNote::NoSymbol { path, line, symbol } => format!(
                "{symbol} does not occur on line {line} of {path}; read the line and give the symbol as written there"
            ),
            ToolNote::Stale(path) => format!("{path} changed meanwhile; nothing was applied. Ask again."),
            ToolNote::UnknownAction(id) => {
                format!("no code action has the id {id}; list them again with code_actions")
            }
            ToolNote::OutsideProject(path) => {
                format!("the change reaches {path} outside the project; nothing was applied")
            }
            ToolNote::NoAnswer => "The language server did not answer in time.".into(),
            ToolNote::LanguageFailed(detail) => format!("the language server failed: {detail}"),
        }
    }
}

/// The words for what the agent tells the user; the app gives them in the interface language.
pub trait Wording: Send + Sync {
    /// A notice in the thread.
    fn note(&self, note: &Note) -> String;
    /// What a tool call's card says.
    fn tool(&self, note: &ToolNote) -> String;
    /// Why a call asks.
    fn reason(&self, reason: &Reason) -> String;
    /// What a rule allows.
    fn rule(&self, rule: &Rule) -> String;
    /// The rights beyond the sandbox a grant gives.
    fn grant(&self, grant: &Grant) -> String {
        format!("{grant:?}")
    }
    /// Why a command asks for rights beyond the sandbox, with the agent's reason.
    fn widening(&self, widen: &Widen) -> String {
        format!("{widen:?}")
    }
    /// A failed request in a few words, for the notice that it is tried again.
    fn retry(&self, error: &ProviderError) -> String;
}

/// Wording that names each value by its Rust form, for tests and tools without an interface.
#[derive(Debug, Clone, Copy, Default)]
pub struct Plain;

impl Wording for Plain {
    fn note(&self, note: &Note) -> String {
        format!("{note:?}")
    }

    fn tool(&self, note: &ToolNote) -> String {
        format!("{note:?}")
    }

    fn reason(&self, reason: &Reason) -> String {
        format!("{reason:?}")
    }

    fn rule(&self, rule: &Rule) -> String {
        format!("{rule:?}")
    }

    fn retry(&self, error: &ProviderError) -> String {
        format!("{:?}", error.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_reads_what_went_wrong_with_the_path_and_how_to_go_on() {
        let cases = [
            (ToolNote::InvalidJson, "The input was not a valid JSON object."),
            (ToolNote::Declined, "The user declined this call."),
            (ToolNote::Withdrawn, "The user cancelled."),
            (
                ToolNote::Io {
                    path: "src/a.rs".into(),
                    detail: "Permission denied".into(),
                },
                "src/a.rs: Permission denied",
            ),
            (ToolNote::Folder("src".into()), "src is a folder; list it with glob"),
            (
                ToolNote::TooLarge {
                    path: "big.bin".into(),
                    bytes: 9_000_000,
                },
                "big.bin is too large to read (9000000 bytes)",
            ),
            (ToolNote::Binary("logo.png".into()), "logo.png holds binary data"),
            (
                ToolNote::EmptyEdit,
                "old_string is empty; use write_file to create a file",
            ),
            (ToolNote::NoChange, "old_string and new_string are the same"),
            (
                ToolNote::NotFound("a.rs".into()),
                "old_string does not occur in a.rs; read the file and copy the text exactly",
            ),
            (
                ToolNote::Ambiguous {
                    path: "a.rs".into(),
                    count: 3,
                },
                "old_string occurs 3 times in a.rs; include more surrounding text or set replace_all",
            ),
            (
                ToolNote::NotWeb("ftp://x".into()),
                "ftp://x is not an http or https address",
            ),
            (ToolNote::NoHost("https://".into()), "https:// names no host"),
            (
                ToolNote::NotText {
                    url: "https://x/a.pdf".into(),
                    kind: "application/pdf".into(),
                },
                "https://x/a.pdf is application/pdf, not text",
            ),
            (
                ToolNote::Pattern("unclosed group".into()),
                "invalid pattern: unclosed group",
            ),
            (
                ToolNote::NotStarted("No such file".into()),
                "the command did not start: No such file",
            ),
            (ToolNote::TodoStatus("later".into()), "unknown to-do status \"later\""),
            (ToolNote::EmptyFile("a.rs".into()), "a.rs is empty."),
            (
                ToolNote::PastEnd {
                    path: "a.rs".into(),
                    lines: 12,
                },
                "a.rs has only 12 lines.",
            ),
        ];
        for (note, text) in cases {
            assert_eq!(note.for_model(), text, "{note:?}");
        }
    }

    #[test]
    fn problems_are_listed_one_per_line_like_a_compiler_prints_them() {
        let problem = |line, severity, message: &str| Problem {
            path: "src/main.rs".into(),
            line,
            column: 5,
            severity,
            message: message.into(),
        };
        let note = ToolNote::Diagnostics(vec![
            problem(3, Severity::Error, "E0425 cannot find value `x` (rustc)"),
            problem(7, Severity::Warning, "unused variable"),
            problem(9, Severity::Info, "consider this"),
            problem(11, Severity::Hint, "remove this"),
        ]);
        assert_eq!(
            note.for_model(),
            "src/main.rs:3:5: error: E0425 cannot find value `x` (rustc)\n\
             src/main.rs:7:5: warning: unused variable\n\
             src/main.rs:9:5: info: consider this\n\
             src/main.rs:11:5: hint: remove this"
        );
    }
}
