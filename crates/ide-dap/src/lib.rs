//! Debugging through the Debug Adapter Protocol (B1 in docs/phase-11.md, E93): sessions with their adapters, the
//! adapters the app knows and installs, launch configurations, and who owns which process (Review C7).
//!
//! A [`Session`] speaks to one adapter on threads of its own, so no call blocks and no async runtime runs beside
//! AppKit's run loop: requests answer through a [`Reply`] on a background thread, and [`Event`]s arrive through the
//! callback given at the start, each with the session's [`SessionId`]. Lines and columns count from 1, columns in
//! UTF-16 code units.
//!
//! The usual way in is [`start`]: it checks trust, builds what the configuration asks Cargo for, finds the adapter
//! with [`Adapters`] and starts the session. Configurations come from `.vscode/launch.json` ([`launch_configs`]),
//! from the file in the editor ([`current_program`]) or from a process to attach to ([`processes`],
//! [`LaunchConfig::attach`]).
//!
//! Who owns what: the adapter always belongs to the app and runs under `ide_process::Supervisor`. A launched program
//! belongs to its session, and [`Session::stop`] ends it: `terminate`, after a grace period `disconnect`, last the
//! supervisor ends the adapter's process group, and a program that outlived it goes with its own group. An attached
//! program is never signalled: stopping detaches with `disconnect` and `terminateDebuggee: false`. A program the
//! adapter runs through `runInTerminal` belongs to that terminal tab. [`stop_all`] does this for every session when
//! the app quits, and the supervisor's own shutdown does it too through the graceful step each session registers.
//!
//! Nothing a project configures runs before the user trusted the folder: [`start`], [`launch_configs`] and
//! [`current_program`] take that decision as an argument and refuse without it. With the feature `testing`,
//! `fake::Script` is an adapter without a process, for tests and the self-test.
//!
//! In a remote workspace the adapter and the program run on the server and the paths cross both ways ([`There`],
//! [`prepare_there`], E216); the panel and the breakpoints stay here.
//!
//! [`model`] is what the app's debugger panel decides without a window (E98): its sessions, the selected frame,
//! breakpoints, the inspector, consoles and which commands can run, with the effects the controller carries out.
//! [`kept`] is what a project keeps of it between launches, in its layout file beside the window tabs.

#![deny(unsafe_code)]

mod adapter;
mod connection;
mod convert;
mod current;
mod discover;
mod error;
mod explain;
#[cfg(any(test, feature = "testing"))]
pub mod fake;
mod filters;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod install;
pub mod kept;
mod launch;
pub mod model;
#[expect(unsafe_code, reason = "probes and signals processes through libc")]
mod ownership;
mod prepare;
#[expect(unsafe_code, reason = "reads the user id from the kernel")]
mod processes;
pub mod protocol;
pub mod replay;
mod session;
#[cfg(test)]
mod stub_tests;
mod there;
mod types;

pub use adapter::{Adapter, AdapterKind, free_port};
pub(crate) use current::CurrentError;
pub use current::{TestProgram, current_program, test_program};
pub use discover::{Adapters, Install, Missing};
pub use error::{Error, Refusal};
pub use filters::{Languages, offered as offered_filters};
pub(crate) use filters::{RUST_PANIC, rust_panic};
pub use launch::{ConfigError, Entry, LaunchConfig, LaunchError, Variables, launch_configs};
pub use prepare::{StartError, prepare, start};
pub use processes::{Process, processes};
pub use session::{Event, Session, Setup, TerminalAnswer, stop_all, wait};
pub use there::{There, current_program_there, prepare_there, processes_there, test_program_there};
pub(crate) use types::Breakpoint;
pub use types::{
    Capabilities, Completion, End, EndReason, EvaluateContext, Evaluation, ExceptionFilter, FrameId, Output,
    OutputCategory, Program, Reply, Request, Scope, SessionId, Source, SourceBreakpoint, StackFrame, State, Stop,
    StopReason, TerminalRequest, Thread, ThreadId, Variable, VariablesRef,
};
