//! The messages both ways. The app calls, the service answers each call once; in between the service may ask the app
//! for what an extension wants, one question at a time for each call.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::host::{Command, HostAnswer, HostCall};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToService {
    /// The first message.
    Hello {
        version: u32,
    },
    Call {
        id: u64,
        call: Call,
    },
    /// The answer to [`ToApp::Ask`] of the same number.
    Answer {
        ask: u64,
        answer: HostAnswer,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToApp {
    /// The answer to the app's.
    Hello {
        version: u32,
    },
    Done {
        id: u64,
        outcome: Result<Done, Failure>,
    },
    /// What the extension running in `call` asks for.
    Ask {
        ask: u64,
        call: u64,
        wanted: HostCall,
    },
}

/// What the app asks for. Extensions, grammars and documents go by numbers the app gives them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Call {
    /// Compiles the extension's code beside it, so that starting it later is quick.
    Prepare,
    /// Compiles the grammar beside it, as `Prepare`.
    PrepareGrammar {
        name: String,
    },
    /// Starts the extension whose code is beside it.
    Load {
        extension: u64,
        /// The version of the interface the manifest names, for code that does not name one.
        declared: Option<ApiVersion>,
        /// The path of the work folder, as the extension gets to see it.
        work: String,
    },
    Unload {
        extension: u64,
    },
    Run {
        extension: u64,
        worktree: Worktree,
        operation: Operation,
    },
    /// Loads the grammar beside it with the query that names its colours.
    LoadGrammar {
        grammar: u64,
        name: String,
        query: String,
        /// The query that finds texts in other languages; empty for none.
        embeds: String,
    },
    UnloadGrammar {
        grammar: u64,
    },
    /// Parses the text beside it.
    Open {
        document: u64,
        grammar: u64,
        revision: u64,
    },
    /// Brings a document to `revision` and parses it again.
    Edit {
        document: u64,
        revision: u64,
        edits: Vec<Edit>,
    },
    /// The colours of the bytes from `start` to `end` at `revision`.
    Colour {
        document: u64,
        revision: u64,
        start: u32,
        end: u32,
    },
    Close {
        document: u64,
    },
}

/// A piece of a text replaced by another; the bytes are those of the text the edits before it left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub start: u32,
    pub end: u32,
    pub text: String,
}

/// The folder an extension works for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub id: u64,
    pub root: String,
}

/// What an extension is asked about the language server `server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Command {
        server: String,
    },
    InitializationOptions {
        server: String,
    },
    WorkspaceConfiguration {
        server: String,
    },
    /// What it adds to the start of another server, `target`.
    AdditionalInitializationOptions {
        server: String,
        target: String,
    },
    AdditionalWorkspaceConfiguration {
        server: String,
        target: String,
    },
    Labels {
        server: String,
        completions: Vec<Completion>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Done {
    Nothing,
    /// The extension's code is compiled or runs, for this version of the interface.
    Loaded(ApiVersion),
    Command(Command),
    /// JSON the extension wrote, which nobody read yet.
    Json(Option<String>),
    /// One for each completion.
    Labels(Vec<Option<CompletionLabel>>),
    /// The names of the grammar's captures.
    Captures(Vec<String>),
    /// The [`Span`](crate::Span)s travel beside it.
    Spans {
        embedded: Vec<Embedded>,
    },
}

/// A text in another language within a document, which may reach beyond the bytes asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Embedded {
    /// The first byte.
    pub start: u32,
    /// The byte after the last.
    pub end: u32,
    /// What the document or its grammar calls the language.
    pub language: String,
}

/// Why a call failed while the service goes on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// The extension or grammar cannot be loaded, with the reason.
    Broken(String),
    /// It was built for a version of the interface this app does not have (R200).
    Interface(ApiVersion),
    /// The extension stopped in the middle of the call and is gone.
    Trapped(String),
    /// The extension answered with this error.
    Refused(String),
    /// It took longer than it may.
    TooSlow,
    /// The document, grammar or extension is not there, or at another revision.
    Unknown,
    /// The text or an edit of it cannot be used.
    Invalid,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Broken(why) => write!(f, "it cannot be loaded: {why}"),
            Failure::Interface(version) => write!(f, "it needs version {version} of the interface"),
            Failure::Trapped(why) => write!(f, "it stopped: {why}"),
            Failure::Refused(why) => f.write_str(why),
            Failure::TooSlow => f.write_str("it took too long"),
            Failure::Unknown => f.write_str("it is not loaded"),
            Failure::Invalid => f.write_str("the text cannot be used"),
        }
    }
}

/// A version of the interface of extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ApiVersion(pub u16, pub u16, pub u16);

impl ApiVersion {
    /// The oldest version that runs (E549).
    pub const OLDEST: ApiVersion = ApiVersion(0, 1, 0);

    /// Whether extensions built for it run.
    pub fn is_known(self) -> bool {
        self >= ApiVersion::OLDEST && (self.0, self.1) <= (0, 7)
    }

    /// The version `text`, such as `0.7.0`.
    pub fn parse(text: &str) -> Option<ApiVersion> {
        let mut parts = text.split(['.', '-', '+']).map(|part| part.parse().ok());
        Some(ApiVersion(parts.next()??, parts.next()??, parts.next()??))
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A completion of a language server, as far as extensions see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub label: String,
    /// The two parts of the protocol's `labelDetails`, if it has any.
    pub label_details: Option<(Option<String>, Option<String>)>,
    pub detail: Option<String>,
    /// The protocol's number of its kind.
    pub kind: Option<i32>,
    /// The protocol's number of the format of its text.
    pub insert_text_format: Option<i32>,
}

/// How a completion is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionLabel {
    /// Code of the language, from which the parts take their text and colours.
    pub code: String,
    pub parts: Vec<LabelPart>,
    /// The bytes of the shown label that filtering looks at.
    pub filter: (u32, u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelPart {
    /// The bytes of the code from the first to before the second.
    Code(u32, u32),
    /// Text of its own, with the name of its colour.
    Text(String, Option<String>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interfaces_from_0_1_to_0_7_are_known() {
        for known in ["0.1.0", "0.2.0", "0.6.0", "0.7.0", "0.7.3", "0.7.0-dev"] {
            assert!(ApiVersion::parse(known).unwrap().is_known(), "{known}");
        }
        for other in ["0.0.6", "0.8.0", "1.0.0"] {
            assert!(!ApiVersion::parse(other).unwrap().is_known(), "{other}");
        }
        assert_eq!(ApiVersion::parse("0.7"), None);
        assert_eq!(ApiVersion::parse("0.70000.1"), None);
    }
}
