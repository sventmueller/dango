//! What the four agent sessions share (E204): the [`AgentSession`] trait the driver of the sessions calls without
//! asking which path it drives, the [`SessionExtras`] only some paths offer beside it, the [`Held`] state of every
//! session, changed under one lock with its thread, the [`Core`] of the life of those with a process (it under the
//! supervisor, the events and one end, also after a panic), the [`Event`] each session tells and the user's answers,
//! the [`Reply`] to a request, the [`Asks`] that wait for the user, the [`Turn`] of the paths whose server confirms it
//! apart, and the helpers each protocol needs alike: the bounded writer to an agent's input, reading its output by
//! lines, `--version`, unified diffs and attachments as text; and the plain types both the Claude CLI and the own
//! agent read: the Messages API's stream events, the language servers' diagnostics, the editor's unsaved documents and
//! the contract of the own agent's language tools.
//!
//! One panic policy holds for every path: a panic of the one who hears an event is caught and reported through
//! `ide_core::diag::report`, and costs that event, not the session. Locks are taken with
//! `ide_core::LockIgnoringPoison`.

#![forbid(unsafe_code)]

pub mod acceptance;
pub mod answer;
pub mod anthropic;
pub mod asks;
pub mod attach;
pub mod buffers;
pub mod core;
pub mod diagnostics;
pub mod diff;
pub mod error;
mod error_kind;
pub mod event;
pub mod held;
pub mod json;
pub mod language;
pub mod lines;
pub mod mapping;
pub mod reply;
pub mod session;
pub mod session_error;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod turn;
pub mod unreadable;
pub mod version;
pub mod writer;

pub use acceptance::{Acceptance, Prompts};
pub use answer::{Choice, PermissionAnswer, PlanAnswer, can_decline};
pub use asks::{Ask, Asks};
pub use core::{Core, END_GRACE, Ending, StartError, Started, spawn};
pub use error::{AgentError, ErrorKind};
pub use event::{Event, Failure, FailureKind};
pub use held::{Held, SessionState};
pub use reply::{Answering, Callback, Reply, Unanswered};
pub use session::{
    AgentSession, Done, DoneWith, Joined, Joining, ModelSwitch, OptionAnswers, Pairing, PlanAnswers, PromptSigns,
    QuestionAnswers, RemoteControl, Resyncing, SchemaPrompts, SessionExtras, SessionSettings, SharedExtras, TaskStops,
    UsageWindow,
};
pub use session_error::{Cause, PathFailure, SessionError};
pub use turn::Turn;
pub use unreadable::Unreadable;
pub use version::Version;
pub use writer::{WriteError, Writer};
