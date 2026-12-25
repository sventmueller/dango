//! Runs extensions without a window (E548, E549, E551, E554): starts the sandboxed service with their code and
//! grammars, watches its time and memory from outside, does what extensions ask for within the user's rights, says how
//! their language servers start ([`Extensions`]) and colours documents ([`Highlighter`]).
//!
//! The service is not linked here; it is a program of its own, `ide-extension-service`.

#![forbid(unsafe_code)]

mod app;
mod calls;
mod download;
mod error;
mod extensions;
mod fetch;
mod folder;
mod github;
mod highlight;
mod link;
mod npm;
mod programs;
mod rights;
mod service;
mod starter;
mod zip;

pub use app::{Access, App, SettingsQuery};
pub use error::{Error, ServiceError};
pub use extensions::{Extensions, ServerStart, Setup};
pub use highlight::{Colours, DocumentNumber, Grammar, Highlighter, Update};
pub use ide_extension_wire::{ApiVersion, Completion, CompletionLabel, Failure, LabelPart, Span, Status};
pub use rights::{Decision, Request, Right};
#[cfg(target_os = "macos")]
pub use starter::XpcStarter;
pub use starter::{Control, ProcessStarter, Started, Starter};
