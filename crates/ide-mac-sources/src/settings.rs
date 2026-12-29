//! What the user's own app asks its server of the Mac's sources, and what it hears: the calls and events of the add-on
//! `ide_wire::capability::MAC_SOURCES`. The answers say how the sources stand, never what is in them.

use serde::{Deserialize, Serialize};

use crate::draft::MessageDraft;
use crate::wire::{Source, State};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Answers [`MacSources`], as every call does.
    MacSources {},
    /// Has macOS ask the user for a source.
    AskAccess {
        source: Source,
    },
    /// Shows the window of the reading program in which the user chooses the chats.
    ChooseChats {},
    LetAutomations {
        automations: ReachChange,
    },
    /// Takes a draft off the list, opened or not.
    DropDraft {
        draft: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Event {
    /// The drafts changed.
    MacSourcesChanged {},
}

/// What the central workspace's own automations may read, such as its morning overview.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationReach {
    /// Events and reminders.
    pub calendar: bool,
    /// The released chats.
    pub messages: bool,
}

/// The parts of an [`AutomationReach`] the user turned; one that is not here stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReachChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<bool>,
}

impl ReachChange {
    pub fn apply(self, reach: AutomationReach) -> AutomationReach {
        AutomationReach {
            calendar: self.calendar.unwrap_or(reach.calendar),
            messages: self.messages.unwrap_or(reach.messages),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacSources {
    /// None where the reading program says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    /// Why it says nothing, or why what the call asked for was not done, in the user's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub automations: AutomationReach,
    /// The latest last.
    pub drafts: Vec<MessageDraft>,
}
