//! How a command line reads as far as approvals need it: its commands, their words, and the git commands among them
//! that destroy work git cannot bring back (E27). Every agent kind asks before those through the same matcher. Also
//! the files a command sends its output to, where a background command's output is to be found.
//!
//! A parser builds a syntax tree of the command line (`syntax`), which `Reading` flattens to the steps it takes. What
//! the parser does not know, or what bash and zsh read differently, is not understood: it always asks, and no stored
//! rule covers it.

mod git;
mod grammar;
mod lexer;
mod options;
mod output;
mod program;
mod steps;
pub mod syntax;
mod wrapper;

pub use output::output_files;
use serde_json::Value;
pub use steps::{Call, Step};
use syntax::{Command, CommandKind, List, Pipeline, Word};

/// A git command that destroys work git cannot bring back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destructive {
    /// `git push --force` rewrites the remote's history.
    ForcePush,
    /// `git reset --hard` discards uncommitted changes.
    ResetHard,
    /// `git clean -f` deletes untracked files.
    Clean,
    /// `git stash drop` deletes a stash entry.
    StashDrop,
    /// `git stash clear` deletes every stash entry.
    StashClear,
}

/// Why a command needs a question every time, whatever is stored or allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlwaysAsk {
    /// It destroys work that git cannot bring back.
    Destructive(Destructive),
    /// It could not be understood, so nobody knows what it runs.
    NotUnderstood,
}

/// A command line as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    steps: Vec<Step>,
}

impl Reading {
    /// Reads the command line `command`.
    pub fn of(command: &str) -> Reading {
        Reading {
            steps: steps::steps(&grammar::parse(command, 0)),
        }
    }

    /// Reads a program with its arguments, which no shell expands.
    pub fn of_arguments<'a>(arguments: impl IntoIterator<Item = &'a str>) -> Reading {
        let command = Command {
            kind: CommandKind::Simple {
                assignments: Vec::new(),
                words: arguments.into_iter().map(Word::literal).collect(),
            },
            redirects: Vec::new(),
        };
        Reading {
            steps: steps::steps(&List(vec![Pipeline(vec![command])])),
        }
    }

    /// What it does, in order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The programs it runs, in order.
    pub fn calls(&self) -> impl Iterator<Item = &Call> {
        self.steps.iter().filter_map(|step| match step {
            Step::Call(call) => Some(call),
            _ => None,
        })
    }

    /// Whether every part of it could be understood.
    pub fn is_understood(&self) -> bool {
        !self.steps.contains(&Step::NotUnderstood)
    }

    /// Whether a stored rule may cover it: it is understood, and what it runs is known without running anything, not
    /// named by a variable or a substitution.
    pub fn is_known(&self) -> bool {
        self.is_understood() && self.calls().all(|call| call.named)
    }

    /// How it destroys work that git cannot bring back, if it does: a forced push, `reset --hard`, `clean` with `-f`, or
    /// dropping or clearing the stash; also inside `sh -c '…'`, `bash -lc "…"` and `eval`.
    pub fn destructive(&self) -> Option<Destructive> {
        self.calls().find_map(Call::destructive)
    }

    /// Why it needs a question every time, if it does.
    pub fn always_asks(&self) -> Option<AlwaysAsk> {
        match self.destructive() {
            Some(why) => Some(AlwaysAsk::Destructive(why)),
            None => (!self.is_understood()).then_some(AlwaysAsk::NotUnderstood),
        }
    }
}

impl Call {
    /// How this one command destroys work, without the script it may run.
    pub fn destructive(&self) -> Option<Destructive> {
        // `env -S` holds words of the command inside one of its own.
        git::destructive_part(&self.words).or_else(|| git::destructive_part(&wrapper::program(&self.words).words))
    }
}

/// How `command` destroys work that git cannot bring back, if it does.
pub fn destructive_git(command: &str) -> Option<Destructive> {
    Reading::of(command).destructive()
}

/// Why `command` needs a question every time, if it does.
pub fn always_asks(command: &str) -> Option<AlwaysAsk> {
    Reading::of(command).always_asks()
}

/// The command line a tool call's input runs, whether one string or a list of words.
pub fn command_of(input: &Value) -> Option<String> {
    match input.get("command")? {
        Value::String(command) => Some(command.clone()),
        Value::Array(parts) => Some(parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

/// Why the command a tool call's `input` runs needs a question every time, if it does.
pub fn always_asks_input(input: &Value) -> Option<AlwaysAsk> {
    let line = command_of(input)?;
    match input.get("command") {
        Some(Value::Array(parts)) if parts.len() > 1 => {
            // A list is the program's arguments, whose quotes and operators the joined line misreads; some agents put
            // pieces of a command line in it all the same.
            destructive_git(&line)
                .map(AlwaysAsk::Destructive)
                .or_else(|| Reading::of_arguments(parts.iter().filter_map(Value::as_str)).always_asks())
        }
        _ => always_asks(&line),
    }
}

#[cfg(test)]
mod bash_tests;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod tests;
