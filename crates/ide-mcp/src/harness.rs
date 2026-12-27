//! Registering the program with the agents installed on this Mac, through each agent's own command, so that sessions
//! the app does not start have the tools too. Only OpenCode's entry is taken out of its file by the app itself,
//! since OpenCode has no command for it.

use std::path::Path;

use ide_core::explain::Explained;
use serde_json::Value;

use crate::{CLIENT_ARG, FOLDER, PROGRAM, SERVER};

/// An agent that takes tool servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Harness {
    Claude,
    Codex,
    OpenCode,
    Antigravity,
}

/// What an agent has registered under the server's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registered {
    No,
    /// The program of this app.
    Ours,
    /// The program of another build of the app, such as the release's while a debug build runs.
    Elsewhere,
    /// Something else of that name, which stays as it is.
    Other,
}

/// What brings an agent's registration in line with the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Leave,
    Add,
    Remove,
}

/// How an agent on this Mac stands to the tool server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    NotInstalled,
    Has(Registered),
    /// Its command failed, for this reason; empty when it gave none.
    Failed(String),
}

impl Harness {
    pub const ALL: [Harness; 4] = [Harness::Claude, Harness::Codex, Harness::OpenCode, Harness::Antigravity];

    /// How settings and the program's arguments name it.
    pub fn id(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Codex => "codex",
            Harness::OpenCode => "opencode",
            Harness::Antigravity => "antigravity",
        }
    }

    /// Its name as the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            Harness::Claude => "Claude Code",
            Harness::Codex => "Codex",
            Harness::OpenCode => "OpenCode",
            Harness::Antigravity => "Antigravity",
        }
    }

    /// The command it is installed as.
    pub fn command(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Codex => "codex",
            Harness::OpenCode => "opencode",
            Harness::Antigravity => "agy",
        }
    }

    /// The arguments that say what is registered, for [`Harness::registered`].
    pub fn asks(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &["mcp", "get", SERVER],
            Harness::Codex => &["mcp", "get", SERVER, "--json"],
            // Its `mcp list` leaves out the command, and without `--standalone` it starts a server that stays.
            Harness::OpenCode => &["debug", "config", "--standalone"],
            Harness::Antigravity => &["mcp", "list"],
        }
    }

    /// The agent an id of the settings names.
    pub fn of_id(id: &str) -> Option<Harness> {
        Harness::ALL.into_iter().find(|harness| harness.id() == id)
    }

    /// Reads what the command of [`Harness::asks`] printed; `program` is the app's. An error is the agent's reason for
    /// not answering, empty when it gave none.
    pub fn registered(
        self,
        succeeded: bool,
        stdout: &str,
        stderr: &str,
        program: &Path,
    ) -> Result<Registered, Explained> {
        if !succeeded {
            let unknown = matches!(self, Harness::Claude | Harness::Codex) && stderr.contains("No MCP server named");
            return if unknown {
                Ok(Registered::No)
            } else {
                Err(Explained(reason(stderr)))
            };
        }
        let entry = match self {
            Harness::Claude => Some(line_after(stdout, "Command: ")),
            Harness::Codex => Some(codex_command(&parsed(stdout)?)),
            Harness::OpenCode => opencode_entry(&parsed(stdout)?),
            Harness::Antigravity => antigravity_entry(stdout),
        };
        Ok(match entry {
            None => Registered::No,
            Some(None) => Registered::Other,
            Some(Some(command)) if Path::new(&command) == program => Registered::Ours,
            Some(Some(command)) if Path::new(&command).ends_with(Path::new(FOLDER).join(PROGRAM)) => {
                Registered::Elsewhere
            }
            Some(Some(_)) => Registered::Other,
        })
    }

    /// What to do where the user wants the agent to have the tools, or not, and `registered` is there.
    pub fn step(self, wanted: bool, registered: Registered) -> Step {
        match (wanted, registered) {
            (true, Registered::No) => Step::Add,
            (false, Registered::Ours) => Step::Remove,
            _ => Step::Leave,
        }
    }

    /// The arguments that register `program` for every project of the user.
    pub fn adds(self, program: &Path) -> Vec<String> {
        let place: &[&str] = match self {
            Harness::Claude => &["-s", "user"],
            Harness::OpenCode => &["--global"],
            Harness::Codex | Harness::Antigravity => &[],
        };
        let program = program.to_string_lossy();
        ["mcp", "add"]
            .iter()
            .chain(place)
            .copied()
            .chain([SERVER, "--", &program, CLIENT_ARG, self.id()])
            .map(str::to_owned)
            .collect()
    }

    /// The arguments that take the registration back; `None` for an agent without a command for it, whose file
    /// [`crate::opencode_file`] changes.
    pub fn removes(self) -> Option<&'static [&'static str]> {
        match self {
            Harness::Claude => Some(&["mcp", "remove", "-s", "user", SERVER]),
            Harness::Codex | Harness::Antigravity => Some(&["mcp", "remove", SERVER]),
            Harness::OpenCode => None,
        }
    }
}

/// The first line of `stderr` that says something, short enough to show.
pub fn reason(stderr: &str) -> String {
    let line = stderr.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or_default();
    line.strip_prefix("Error: ").unwrap_or(line).chars().take(200).collect()
}

fn parsed(stdout: &str) -> Result<Value, Explained> {
    serde_json::from_str(stdout).map_err(|_| Explained(String::new()))
}

fn line_after(text: &str, start: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim_start().strip_prefix(start))
        .map(str::to_owned)
}

fn codex_command(entry: &Value) -> Option<String> {
    entry.pointer("/transport/command")?.as_str().map(str::to_owned)
}

/// The entry in the last of OpenCode's configuration files that has one, which wins there, with its command if it is a
/// program.
fn opencode_entry(sources: &Value) -> Option<Option<String>> {
    let sources = sources.as_array()?.iter().rev();
    let entry = sources
        .into_iter()
        .find_map(|source| crate::opencode_file::entry(source.get("info")?))?;
    Some(entry.pointer("/command/0").and_then(Value::as_str).map(str::to_owned))
}

/// The row of the table with NAME, TYPE, STATUS and COMMAND/URL, with the program in its last column; the program's
/// path may hold spaces.
fn antigravity_entry(table: &str) -> Option<Option<String>> {
    let row = table
        .lines()
        .find(|line| line.split_whitespace().next() == Some(SERVER))?;
    let command = row.find(" /").map(|at| &row[at + 1..]);
    let program = command.map(|command| command.split(&format!(" {CLIENT_ARG} ")).next().unwrap_or(command));
    Some(program.map(|program| program.trim_end().to_owned()))
}

#[cfg(test)]
mod tests;
