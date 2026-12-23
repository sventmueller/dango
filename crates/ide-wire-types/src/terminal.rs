use std::path::PathBuf;

use ide_base::json::{As, List, NameValue};
use ide_base::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What [`crate::Call::OpenTerminal`] starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSpec {
    pub program: TerminalProgram,
    #[serde(rename = "folder", alias = "cwd")]
    pub cwd: PathBuf,
    pub columns: u16,
    pub rows: u16,
    /// The program's environment, as the client's login shell has it; empty for the server's own login-shell environment.
    #[serde(with = "As::<List<NameValue>>")]
    pub env: Vec<(String, String)>,
    /// Whether the server injects its shell integration, which it keeps beside itself.
    pub shell_integration: bool,
    pub ssh_integration: bool,
    pub scrollback: usize,
    /// A name the client gives it, so a client that lost its connection finds it again by name.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalProgram {
    /// The user's shell as a login shell.
    LoginShell(PathBuf),
    Command {
        program: PathBuf,
        args: Vec<String>,
    },
    /// `ssh` with its arguments.
    Ssh(Vec<String>),
}

/// The answer to [`crate::Call::OpenTerminal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenedTerminal {
    #[serde(rename = "terminal")]
    pub id: u64,
    /// The process number of the terminal's program on the server's machine.
    pub pid: u32,
}

/// The terminals of a server, at the revision that rises with every change of what the list shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalList {
    pub revision: u64,
    pub terminals: Vec<TerminalInfo>,
}

/// One terminal the server holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInfo {
    #[serde(rename = "terminal")]
    pub id: u64,
    #[serde(rename = "folder")]
    pub cwd: PathBuf,
    pub title: String,
    /// The program in front.
    pub front: TerminalFront,
    /// Whether that program reads a password.
    pub password: bool,
    pub running: bool,
    #[serde(default)]
    pub name: Option<String>,
    /// The process number of the terminal's program on the server's machine.
    pub pid: u32,
}

/// The program in front in a terminal, as far as it matters to a client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum TerminalFront {
    /// A coding agent, by the name of its executable.
    Agent(String),
    /// A session on another machine, such as `ssh`.
    Remote(String),
    /// The shell waits for input.
    Shell(String),
    /// Any other program, also one of a sort this build does not know.
    Other(String),
    /// Nothing is known of it.
    Unknown,
}

// The name of a program is worth showing also where a newer server tells its sort.
reads_unknown_as!(TerminalFront, |came| {
    let sorts = came.value().as_object();
    let name = sorts.and_then(|sorts| sorts.values().next()).and_then(Value::as_str);
    name.map_or(TerminalFront::Unknown, |name| TerminalFront::Other(name.to_owned()))
});

impl TerminalFront {
    /// The program's name, where it is known.
    pub fn name(&self) -> Option<&str> {
        match self {
            TerminalFront::Agent(name)
            | TerminalFront::Remote(name)
            | TerminalFront::Shell(name)
            | TerminalFront::Other(name) => Some(name),
            TerminalFront::Unknown => None,
        }
    }
}
