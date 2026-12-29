//! What the central agent wrote for others, which only the user sends.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Marks;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drafts {
    /// The latest first, those already sent among them.
    pub drafts: Vec<Draft>,
}

/// A mail, message or entry for a connected service. Sending it sends exactly what it holds at its `revision`, once.
// The recorded shape of the protocol tells types by this name, and other add-ons have drafts too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "CentralDraft")]
pub struct Draft {
    pub id: String,
    /// Changes with whatever would be sent.
    pub revision: u64,
    pub kind: DraftKind,
    pub state: DraftState,
    /// The id and the name of the connection it goes through.
    pub connection: String,
    pub connection_name: String,
    /// What the service does with it, by its name and as the user reads it.
    pub action: String,
    pub action_title: String,
    /// Which service gets it.
    pub target: String,
    /// The recipients of a mail; empty for anything else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<String>,
    /// None where the action takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub text: String,
    /// All else that is sent, by the action's own names, such as a channel or a project.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub arguments: Map<String, Value>,
    /// Whether it can have attachments.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_files: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<DraftAttachment>,
    /// Whether every word of it is the agent's, as the user neither changed nor sent it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_ai: bool,
    /// Whose content the agent had before it as it wrote this.
    #[serde(default, skip_serializing_if = "Marks::is_none")]
    pub marks: Marks,
    /// Why it was not sent, or what the user should know before they send it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// When it was written, changed or sent last, in seconds since 1970.
    pub at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftKind {
    Mail,
    /// A text for a service, such as a comment or a message to a channel.
    Message,
    /// An entry with a title, such as a ticket.
    Ticket,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftState {
    Open,
    Sending,
    Sent,
    /// Nobody knows whether it arrived. It is never sent again.
    #[serde(other)]
    Unclear,
}

/// A copy of a file, made when it was attached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftAttachment {
    pub id: String,
    pub name: String,
    /// In bytes.
    pub size: u64,
}

/// All the user can change of a draft.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftText {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub arguments: Map<String, Value>,
}

/// The content of an attachment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachedFile {
    pub name: String,
    /// In Base64.
    pub content: String,
}

/// What the user does with a draft; each is refused where it no longer is at `revision`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum DraftDeed {
    Change {
        content: DraftText,
    },
    /// Puts a file with it, whose `content` is in Base64.
    Attach {
        name: String,
        content: String,
    },
    Detach {
        attachment: String,
    },
    /// Sends it. One that is on its way or sent already at this revision stays as it is.
    Send {},
    Discard {},
    #[serde(other)]
    Unknown,
}
