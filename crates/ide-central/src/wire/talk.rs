//! The conversation with the central agent as a client shows it.

use serde::{Deserialize, Serialize};

use super::{DraftAttachment, Operator};

/// The most files the user may attach to what they say, and the most bytes they have together. In Base64 they stay below
/// the 32 MiB the iPhone's app takes in one answer.
pub const SAID_FILES: usize = 20;
pub const SAID_BYTES: u64 = 18 * 1024 * 1024;

/// Whose content something holds, as `ide_connectors::rights::Marks` has it.
// The recorded shape of the protocol tells types by this name, and the add-on `connectors` has a `Marks` too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "TalkMarks")]
pub struct Marks {
    /// The user's own from a connected service or a folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// Text that strangers can write.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub foreign: bool,
}

impl Marks {
    #[must_use]
    pub fn with(self, other: Marks) -> Marks {
        Marks {
            private: self.private || other.private,
            foreign: self.foreign || other.foreign,
        }
    }

    pub fn is_none(&self) -> bool {
        *self == Marks::default()
    }
}

/// The conversation; for the user it is one, however often it began anew inside.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talk {
    /// Changes whenever the rest does, also over a restart of the server.
    pub revision: u64,
    /// Whether `entries` stand for all a client has, as it asked with no revision or one from too long ago.
    pub whole: bool,
    /// The oldest first.
    pub entries: Vec<TalkEntry>,
    /// Whether there are more before the first of a whole answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub earlier: bool,
    /// Whether the agent works now.
    pub works: bool,
    /// Who answers; none until the user chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator: Option<Operator>,
    /// What its model took since the conversation last began anew.
    #[serde(default)]
    pub spent: Spent,
    /// Whose content the agent has before it now.
    #[serde(default, skip_serializing_if = "Marks::is_none")]
    pub marks: Marks,
    /// Whether the server takes what the user says by speech.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_speech: bool,
    /// Whether it takes files with what the user says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_files: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entries {
    pub entries: Vec<TalkEntry>,
    /// Whether there are more.
    #[serde(default)]
    pub earlier: bool,
}

/// What the model of the central agent took, as far as its provider says it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spent {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
}

impl Spent {
    pub fn add(&mut self, more: Spent) {
        self.requests = self.requests.saturating_add(more.requests);
        self.input = self.input.saturating_add(more.input);
        self.output = self.output.saturating_add(more.output);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TalkEntry {
    /// Grows from entry to entry and stays.
    pub id: u64,
    /// In seconds since 1970.
    pub at: u64,
    /// That of [`Talk`] when it changed last.
    pub revision: u64,
    pub said: Said,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Said {
    User {
        text: String,
        /// The project the user picked for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectRef>,
        /// Whether these are words the user spoke.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        spoken: bool,
        /// What the user attached, read with [`super::Call::ReadSaidFile`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<DraftAttachment>,
    },
    Agent {
        text: String,
        /// Its name.
        agent: String,
        /// More of it is on its way.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        writes: bool,
    },
    /// Something the agent looked at or did, in a line.
    Step {
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
    },
    Card(Card),
    Task(Task),
    /// A note it wrote, or one it only proposes, which [`super::Memory`] shows.
    Noted {
        note: String,
        text: String,
        proposed: bool,
    },
    /// A draft it wrote or changed, which [`super::Drafts`] or the replies to chats show by this id.
    Drafted {
        draft: String,
        title: String,
    },
    /// Why it could not look at something, which the user can change on this page of the settings.
    Barred {
        text: String,
        page: SettingsPage,
    },
    /// What a search brought that the user allowed on a card.
    Found {
        card: u64,
        connection: String,
        text: String,
    },
    /// The conversation began anew inside, with this short account of what came before.
    Anew {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        summary: String,
    },
    /// Why it stopped or could not answer.
    Notice {
        text: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsPage {
    /// Calendar, reminders, contacts and chats of the user's Mac.
    MacSources,
    Connectors,
    /// What the central workspace may read and who answers in it.
    Central,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRef {
    /// The id of the server's workspace.
    pub workspace: String,
    pub name: String,
    /// Its folder as the sidebar shows it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
}

/// What the user decides before the agent may do it. It counts once and only for what it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub state: CardState,
    /// Changes with what the card would do.
    pub revision: u64,
    pub ask: CardAsk,
    /// Whose content the agent had before it as it wrote this, which goes along with it.
    #[serde(default, skip_serializing_if = "Marks::is_none")]
    pub marks: Marks,
    /// Why it came to nothing, or what the user should know before they decide.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    Open,
    /// The user agreed, and it is on its way.
    Taken,
    Done,
    Failed,
    Discarded,
    /// The server ended on the way, so nobody knows; it is never repeated by itself.
    Unclear,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum CardAsk {
    /// To give an agent in a project work.
    Work {
        /// None while several fit and the user has to say which.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectRef>,
        /// Those that fit.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        fits: Vec<ProjectRef>,
        /// Its id, as [`Card`] is changed with, and its name.
        agent: String,
        agent_name: String,
        /// The mode it works in, by name.
        mode: String,
        /// The thread that goes on; none for a new one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
        way: Way,
        /// All the agent gets but for `files`.
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<WorkFile>,
    },
    /// To send words to a service that others or the public may see.
    Search {
        connection: String,
        action: String,
        /// Who gets them.
        target: String,
        /// All that is sent, as JSON.
        arguments: String,
        /// The connection by its id, and the mark of its account, its address and the action, as the user agrees to just
        /// these; without them the card counts for nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mark: Option<String>,
    },
    /// To add or change an event or a reminder on the user's Mac.
    Calendar {
        /// What the user is asked.
        question: String,
        /// All that would stand there, and what stands there now where that differs.
        text: String,
        /// The change with what it replaces, as the server carries it out.
        change: String,
    },
    #[serde(other)]
    Unknown,
}

/// A file as the user attaches it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidFile {
    pub name: String,
    /// In Base64.
    pub content: String,
}

/// A file the user attached to what they said in `entry`, on its way to an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkFile {
    pub entry: u64,
    pub file: DraftAttachment,
}

/// How work is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// In a new thread.
    Start,
    /// To a thread that is open.
    Send,
    /// To one that ended and begins again with it.
    Resume,
    #[serde(other)]
    Unknown,
}

/// Work the central agent gave, whose state the server follows without any AI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub project: ProjectRef,
    pub thread: String,
    /// The server's tab of it.
    pub tab: String,
    /// The name of its agent.
    pub agent: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub state: TaskState,
    /// What it said or does last.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// What it was given last.
    pub text: String,
    /// The entry of the user whose words these are, none where the user agreed on a card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Running,
    /// For the user.
    Waits,
    Failed,
    Done,
    Closed,
    #[serde(other)]
    Unknown,
}
