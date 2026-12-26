//! A project's own environment (E376): what `direnv export json` prints for a folder with an `.envrc` and what
//! `mise env --json` prints for one with a `mise.toml`, layered over the login shell's environment. Both run through
//! the supervisor with the login shell's environment, a deadline and a cancel. The caller decides whether a folder
//! may be evaluated at all: only a trusted folder of this Mac, never a remote workspace's copy (E22, E207).
//!
//! Neither tool is ever told to allow or trust anything: an `.envrc` that direnv blocks, or a `mise.toml` that mise
//! does not trust, gives no variables and an error the caller can log.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use ide_core::{Cancel, LockRepairing};
use serde_json::Value;

use crate::complete::{Failure, Limits, Run};
use crate::supervisor::{Kind, Supervisor};
use crate::tool;

/// The file direnv evaluates.
pub const ENVRC: &str = ".envrc";

/// The files that make mise give a folder its tools and variables.
pub const MISE_FILES: [&str; 2] = ["mise.toml", ".mise.toml"];

/// The most an export may print; a real one is a few kilobytes.
const MOST_PRINTED: usize = 4 * 1024 * 1024;

/// What a project changes in the login shell's environment: a value to set, or `None` for a variable it removes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overlay {
    pub changes: Vec<(String, Option<String>)>,
}

impl Overlay {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// `base` with the changes made: a set variable replaces every entry of its name, a removed one drops them.
    pub fn apply(&self, base: &[(String, String)]) -> Vec<(String, String)> {
        let mut env = base.to_vec();
        for (name, value) in &self.changes {
            env.retain(|(known, _)| known != name);
            if let Some(value) = value {
                env.push((name.clone(), value.clone()));
            }
        }
        env
    }

    fn extend(&mut self, other: Overlay) {
        self.changes.extend(other.changes);
    }
}

/// Which tool a problem came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Direnv,
    Mise,
}

impl Tool {
    fn program(self) -> &'static str {
        match self {
            Tool::Direnv => "direnv",
            Tool::Mise => "mise",
        }
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            Tool::Direnv => &["export", "json"],
            Tool::Mise => &["env", "--json"],
        }
    }
}

/// Why a tool gave no variables.
#[derive(Debug)]
pub enum Problem {
    /// The folder has the tool's file, but the tool is not on the login shell's PATH.
    Missing(Tool),
    /// It could not run to its end, such as past the deadline.
    Run(Tool, Failure),
    /// It ended with an error, such as for an `.envrc` that is not allowed; the end of what it said.
    Refused(Tool, String),
    /// What it printed is not an object of variables.
    Output(Tool, String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Missing(tool) => write!(f, "{} is not on the PATH", tool.program()),
            Problem::Run(tool, failure) => write!(f, "{} {failure}", tool.program()),
            Problem::Refused(tool, said) => write!(f, "{} refused: {said}", tool.program()),
            Problem::Output(tool, why) => write!(f, "{} printed no variables: {why}", tool.program()),
        }
    }
}

/// The tools `folder` itself asks for, by the files it holds.
pub fn tools_of(folder: &Path) -> Vec<Tool> {
    let mut tools = Vec::new();
    if folder.join(ENVRC).is_file() {
        tools.push(Tool::Direnv);
    }
    if MISE_FILES.iter().any(|name| folder.join(name).is_file()) {
        tools.push(Tool::Mise);
    }
    tools
}

/// The folder whose files apply to `dir`: `dir` or the nearest folder above it, up to and including `top`, that holds
/// an `.envrc` or a `mise.toml`.
pub fn config_folder(dir: &Path, top: &Path) -> Option<PathBuf> {
    if !dir.starts_with(top) {
        return None;
    }
    dir.ancestors()
        .take_while(|folder| folder.starts_with(top))
        .find(|folder| !tools_of(folder).is_empty())
        .map(Path::to_path_buf)
}

/// How the tools are run: through `supervisor`, with `env`, the login shell's environment (E10, E23), within
/// `deadline` each, stopped once `cancel` is.
#[derive(Clone, Copy)]
pub struct Resolver<'a> {
    pub supervisor: &'a Supervisor,
    pub env: &'a [(String, String)],
    pub deadline: Duration,
    pub cancel: Option<&'a Cancel>,
}

impl Resolver<'_> {
    /// What `folder`'s files change, direnv's first and mise's over it, with what went wrong on the way.
    pub fn resolve(&self, folder: &Path) -> (Overlay, Vec<Problem>) {
        let mut overlay = Overlay::default();
        let mut problems = Vec::new();
        for tool in tools_of(folder) {
            // mise prints a whole PATH made from the one it got, so it has to get direnv's.
            match self.run(tool, folder, &overlay.apply(self.env)) {
                Ok(found) => overlay.extend(found),
                Err(problem) => problems.push(problem),
            }
        }
        (overlay, problems)
    }

    fn run(&self, tool: Tool, folder: &Path, env: &[(String, String)]) -> Result<Overlay, Problem> {
        // Nothing in the project folder runs as one of the tools (E16).
        let program =
            tool::which_outside(tool.program(), tool::var(self.env, "PATH"), folder).ok_or(Problem::Missing(tool))?;
        let mut command = Command::new(&program);
        command
            .args(tool.args())
            .current_dir(folder)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)));
        let run = Run {
            supervisor: self.supervisor,
            limits: Limits {
                stdout: MOST_PRINTED,
                ..Limits::new(self.deadline)
            },
            cancel: self.cancel,
        };
        let finished = run
            .command(command, Kind::Tool, tool.program(), None)
            .map_err(|failure| Problem::Run(tool, failure))?;
        if !finished.succeeded() {
            return Err(Problem::Refused(tool, finished.stderr.text.trim().to_string()));
        }
        parse(tool, &finished.stdout)
    }
}

/// The variables `tool` printed as a JSON object whose values are strings, or `null` for one to remove; empty output
/// changes nothing.
pub fn parse(tool: Tool, output: &[u8]) -> Result<Overlay, Problem> {
    if output.iter().all(u8::is_ascii_whitespace) {
        return Ok(Overlay::default());
    }
    let value: Value = serde_json::from_slice(output).map_err(|e| Problem::Output(tool, e.to_string()))?;
    let Value::Object(fields) = value else {
        return Err(Problem::Output(tool, "not an object".into()));
    };
    let mut changes = Vec::with_capacity(fields.len());
    for (name, value) in fields {
        match value {
            Value::String(text) => changes.push((name, Some(text))),
            Value::Null => changes.push((name, None)),
            other => changes.push((name, Some(other.to_string()))),
        }
    }
    Ok(Overlay { changes })
}

/// What a resolved overlay depended on: the tools' files in the folder and where direnv and mise keep what the user
/// allowed or trusted, so that `direnv allow` or `mise trust` in a terminal counts at once.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp(Vec<Option<(SystemTime, u64)>>);

impl Stamp {
    fn of(folder: &Path, env: &[(String, String)]) -> Stamp {
        let home = tool::var(env, "HOME").map_or_else(ide_core::paths::home, PathBuf::from);
        let data = tool::var(env, "XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
        let state = tool::var(env, "XDG_STATE_HOME").map_or_else(|| home.join(".local/state"), PathBuf::from);
        let mut places: Vec<PathBuf> = [ENVRC]
            .iter()
            .chain(MISE_FILES.iter())
            .map(|n| folder.join(n))
            .collect();
        places.extend([
            data.join("direnv/allow"),
            data.join("direnv/deny"),
            state.join("mise/trusted-configs"),
        ]);
        Stamp(
            places
                .iter()
                .map(|place| {
                    let meta = std::fs::metadata(place).ok()?;
                    Some((meta.modified().ok()?, meta.len()))
                })
                .collect(),
        )
    }
}

/// The overlays resolved so far, by folder, each until a file it depended on changes. Any thread may ask.
#[derive(Default)]
pub struct Cache {
    known: std::sync::Mutex<HashMap<PathBuf, (Stamp, Overlay)>>,
}

impl Cache {
    pub fn new() -> Cache {
        Cache::default()
    }

    /// `folder`'s overlay if it is resolved and still current, without running anything.
    pub fn current(&self, folder: &Path, env: &[(String, String)]) -> Option<Overlay> {
        let stamp = Stamp::of(folder, env);
        let known = self.known.lock_or_reset("project environments");
        known
            .get(folder)
            .filter(|(was, _)| *was == stamp)
            .map(|(_, overlay)| overlay.clone())
    }

    /// `folder`'s overlay, resolved with `resolver` unless the one known is current; the problems of a new resolve.
    /// A resolve whose tool did not run to its end, such as one cancelled or past its deadline, is not kept.
    pub fn resolve(&self, resolver: &Resolver<'_>, folder: &Path) -> (Overlay, Vec<Problem>) {
        if let Some(overlay) = self.current(folder, resolver.env) {
            return (overlay, Vec::new());
        }
        let stamp = Stamp::of(folder, resolver.env);
        let (overlay, problems) = resolver.resolve(folder);
        if !problems.iter().any(|p| matches!(p, Problem::Run(..))) {
            self.known
                .lock_or_reset("project environments")
                .insert(folder.to_path_buf(), (stamp, overlay.clone()));
        }
        (overlay, problems)
    }
}

#[cfg(test)]
mod tests;
