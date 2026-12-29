//! The app as a tool server for coding agents (docs/phase-40.md): an agent starts the program of this crate and speaks
//! the Model Context Protocol with it over stdin and stdout ([`protocol`]); the program hands each call to the running
//! app over a socket only the user may open ([`link`]), and the app carries it out. [`catalog`] holds the tools,
//! [`policy`] what an agent may do without asking the user, [`harness`] how the program is registered with an agent
//! the app does not start itself, [`code`] how the language tools are answered wherever their servers run, [`place`] what the app leaves beside the program for the time it does not run, and [`settings`] who gets the tools.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod client;
pub mod code;
pub mod harness;
pub mod link;
pub mod opencode_file;
pub mod place;
pub mod policy;
pub mod program;
pub mod protocol;
pub mod reading;
pub mod relay;
pub mod settings;
pub mod wire;

/// What the server is called in every agent's configuration.
pub const SERVER: &str = ide_product::COMMAND;

/// The folder in the app's data folder that holds the program, its [`place::Place`] and the app's socket.
pub const FOLDER: &str = "mcp";

/// The program's file name, in the bundle and in [`FOLDER`].
pub const PROGRAM: &str = "ide-mcp";

/// The argument before the id of the app's own thread whose agent starts the program.
pub const THREAD_ARG: &str = "--thread";

/// The variable with what the server gave the thread's program to prove itself by; only a process that several threads
/// share needs it.
pub const PROOF_VAR: &str = "IDE_MCP_PROOF";

/// The argument before the name of the agent the program is registered with outside the app.
pub const CLIENT_ARG: &str = "--client";
