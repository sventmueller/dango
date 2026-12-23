//! The answer owed to a command of the iPhone, and why one was not carried out.

use ide_companion::Forwarded;
use ide_core::explain::Explained;
use ide_core::lane::Lane;

/// The answer still owed to one command; [`Answer::done`] or [`Answer::detail`] gives it. It carries only the
/// command's id, so a worker thread can hold it and hand it back to the main thread.
#[derive(Debug)]
#[must_use = "the iPhone waits for every command's answer"]
pub struct Answer {
    pub(crate) command: String,
    /// Where the answer goes instead of iCloud, for a command the app's server handed on.
    pub(crate) to: Option<Sink>,
    /// The iPhone's id of a command the server handed on, where the server named it.
    pub(crate) origin: Option<String>,
}

/// Why a command was not carried out, or may not have been, with why in one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    Refused(Explained),
    /// It may have taken effect or not, so the iPhone sends it again only under its id (E412).
    Unclear(Explained),
}

impl From<Explained> for Failed {
    fn from(why: Explained) -> Failed {
        Failed::Refused(why)
    }
}

impl From<ide_ui_agent::Unsent> for Failed {
    fn from(unsent: ide_ui_agent::Unsent) -> Failed {
        match unsent {
            ide_ui_agent::Unsent::Refused(why) => Failed::Refused(why),
            ide_ui_agent::Unsent::Unclear(why) | ide_ui_agent::Unsent::Unknowable(why) => Failed::Unclear(why),
        }
    }
}

/// What takes the answer to a command the app's server handed on.
pub(crate) struct Sink(pub(crate) Box<dyn FnOnce(Forwarded) + Send>);

impl std::fmt::Debug for Sink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sink")
    }
}

/// Where an answer's blocking work runs.
#[derive(Clone, Copy)]
pub enum Off {
    /// On a lane of the app, for short work.
    Lane(&'static Lane),
    /// On a thread of its own, named so, for work that may take minutes such as the network or git hooks.
    Thread(&'static str),
}

impl Answer {
    pub(super) fn new(command: &str) -> Answer {
        Answer {
            command: command.to_owned(),
            to: None,
            origin: None,
        }
    }

    /// The answer to a command the app's server handed on, which goes to `to` instead of iCloud; `origin` is the
    /// iPhone's id of that command where the server named it.
    pub(super) fn forwarded(to: impl FnOnce(Forwarded) + Send + 'static, origin: Option<String>) -> Answer {
        Answer {
            command: "forwarded".to_owned(),
            to: Some(Sink(Box::new(to))),
            origin,
        }
    }

    /// The id of the iPhone's command this answers, also of one the server handed on where it named it.
    pub(crate) fn command(&self) -> Option<&str> {
        match &self.to {
            None => Some(self.command.as_str()),
            Some(_) => self.origin.as_deref(),
        }
    }
}
