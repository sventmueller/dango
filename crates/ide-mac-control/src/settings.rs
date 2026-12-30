//! What the user's own app asks its server of the use of other apps, and what it hears: the calls and events of the
//! add-on `ide_wire::capability::MAC_CONTROL`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::wire::{Right, Rights};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Answers [`MacControl`], as every call does.
    MacControl {},
    /// Whether agents may use other apps at all.
    UseMac { on: bool },
    /// Has macOS ask the user for a right.
    AskRight { right: Right },
    /// Takes back what the user allowed for good of `app` in `project`.
    ForgetApp { project: PathBuf, app: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Event {
    /// What a page of it shows changed.
    MacControlChanged {},
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacControl {
    pub on: bool,
    /// None where the program says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<Rights>,
    /// Why it says nothing, or why what the call asked for was not done, in the user's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// What the user allowed for good, the latest last.
    pub allowed: Vec<Allowed>,
    /// What agents did lately, the latest last.
    pub steps: Vec<MacStep>,
}

/// An app agents of a project may look at unasked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    pub project: PathBuf,
    /// Its bundle identifier.
    pub app: String,
    pub name: String,
}

/// Something an agent did, without what it read or wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacStep {
    /// In seconds since 1970.
    pub at: i64,
    pub agent: String,
    /// The app's name.
    pub app: String,
    pub what: What,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Looked,
    Clicked,
    Typed,
    Pressed,
    Scrolled,
    Dragged,
    /// The user stopped the agent.
    Stopped,
    #[serde(other)]
    Unknown,
}
