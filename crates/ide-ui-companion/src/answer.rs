//! The answer owed to a command of the iPhone.

use std::rc::Rc;

use ide_companion::Forwarded;
use ide_core::lane::Lane;
use ide_ui_common::back::Back;

use crate::state::State;

/// The answer still owed to one command; [`Answer::done`] or [`Answer::detail`] gives it. It carries only the
/// command's id, so a worker thread can hold it and hand it back to the main thread.
#[must_use = "the iPhone waits for every command's answer"]
pub struct Answer {
    pub(crate) command: String,
    /// Where the answer goes instead of iCloud, for a command the app's server handed on.
    pub(crate) to: Option<Sink>,
    /// The iPhone's id of a command the server handed on, where the server named it.
    pub(crate) origin: Option<String>,
    /// The way to the state whose link takes the answer.
    pub(crate) back: Back<State>,
}

/// What takes the answer to a command the app's server handed on.
pub(crate) struct Sink(pub(crate) Box<dyn FnOnce(Forwarded) + Send>);

/// Where an answer's blocking work runs.
#[derive(Clone, Copy)]
pub enum Off {
    /// On a lane of the app, for short work.
    Lane(&'static Lane),
    /// On a thread of its own, named so, for work that may take minutes such as the network or git hooks.
    Thread(&'static str),
}

impl Answer {
    pub(super) fn new(cx: &Rc<State>, command: &str) -> Answer {
        Answer {
            command: command.to_owned(),
            to: None,
            origin: None,
            back: cx.back(),
        }
    }

    /// The answer to a command the app's server handed on, which goes to `to` instead of iCloud; `origin` is the
    /// iPhone's id of that command where the server named it.
    pub(super) fn forwarded(
        cx: &Rc<State>,
        to: impl FnOnce(Forwarded) + Send + 'static,
        origin: Option<String>,
    ) -> Answer {
        Answer {
            command: "forwarded".to_owned(),
            to: Some(Sink(Box::new(to))),
            origin,
            back: cx.back(),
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
