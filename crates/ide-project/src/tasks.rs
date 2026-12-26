//! Tasks (E374): commands named in a `tasks.json`, run in a terminal of the workspace. The user's own are in the data
//! folder, a project's in its settings folder; a project's task replaces the user's of the same label. A project's
//! `.vscode/tasks.json` is imported, its `shell` and `process` tasks only. A folder's tasks, its own and the imported,
//! are read only once the user trusts it (E22).
//!
//! The file is VS Code's shape, written as JSON with comments:
//!
//! ```json
//! {"tasks": [{"label": "check", "type": "shell", "command": "cargo clippy -p ${relativeFileDirname}"}]}
//! ```
//!
//! A `process` task is a program and its arguments, its variables filled in. A `shell` task is a line `/bin/sh` runs,
//! whose variables reach it only as environment variables ([`crate::variables::for_shell`]).
//!
//! A task whose `runOptions` say `"runOn": "worktreeCreate"` sets up each worktree the app makes for a thread (E573).

mod line;
mod vscode;

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

pub use line::{LineError, command_line, git_head, in_turn, quote};

/// The name of the file in the data folder and in a project's settings folder.
pub const FILE: &str = "tasks.json";

/// How a task's command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A line for the shell, with the arguments appended.
    Shell,
    /// A program with its arguments, no shell in between.
    Process,
}

/// Where a task was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// In the project's settings folder.
    Project,
    /// In the project's `.vscode/tasks.json`.
    Imported,
    /// In the user's data folder.
    Global,
}

/// One task, its variables not yet filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// What the user picks it by; unique among the tasks offered.
    pub label: String,
    pub kind: Kind,
    pub command: String,
    pub args: Vec<String>,
    /// The folder it runs in; the workspace's when `None`.
    pub cwd: Option<String>,
    /// Variables it sets besides the login shell's.
    pub env: Vec<(String, String)>,
    /// Whether it runs in each worktree the app makes for a thread (E573).
    pub sets_up_worktrees: bool,
    pub origin: Origin,
}

/// A tasks file that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub file: PathBuf,
    pub why: TasksError,
}

/// Why a tasks file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TasksError {
    /// Reading it failed, as the system says.
    Io(String),
    /// It is not JSON with comments, as the parser says.
    Syntax(String),
    /// It holds no list of tasks.
    NoList,
}

impl std::fmt::Display for TasksError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TasksError::Io(why) | TasksError::Syntax(why) => f.write_str(why),
            TasksError::NoList => f.write_str("no list of tasks"),
        }
    }
}

type Parser = fn(&str, Origin) -> Result<Vec<Task>, TasksError>;

/// The tasks offered in the project `root`: those of `project_dir`, the project's settings folder, then the imported
/// ones, then those of `data_dir`, each label once in that order of precedence. The project's own and imported tasks
/// only when the folder is `trusted`.
pub fn load(root: &Path, project_dir: &Path, data_dir: &Path, trusted: bool) -> (Vec<Task>, Vec<Problem>) {
    let mut problems = Vec::new();
    let mut read = |path: PathBuf, parse: Parser, origin: Origin| match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text, origin).unwrap_or_else(|why| {
            problems.push(Problem { file: path, why });
            Vec::new()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            problems.push(Problem {
                file: path,
                why: TasksError::Io(error.to_string()),
            });
            Vec::new()
        }
    };
    let (own, imported) = if trusted {
        (
            read(project_dir.join(FILE), parse, Origin::Project),
            read(root.join(".vscode").join(FILE), vscode::parse, Origin::Imported),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let global = read(data_dir.join(FILE), parse, Origin::Global);
    (merge([own, imported, global]), problems)
}

/// `lists` as one, a label taken from the first list that has it.
pub fn merge<const N: usize>(lists: [Vec<Task>; N]) -> Vec<Task> {
    let mut merged: Vec<Task> = Vec::new();
    for task in lists.into_iter().flatten() {
        if !merged.iter().any(|known| known.label == task.label) {
            merged.push(task);
        }
    }
    merged
}

/// The tasks of `text`, a tasks file of the app's own; an entry that is no usable task is left out.
pub fn parse(text: &str, origin: Origin) -> Result<Vec<Task>, TasksError> {
    let list = task_list(text)?;
    Ok(list
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|object| task(object, origin, Kind::Shell))
        .collect())
}

fn task_list(text: &str) -> Result<Vec<Value>, TasksError> {
    let value: Value =
        serde_json::from_str(&crate::jsonc::strip(text)).map_err(|e| TasksError::Syntax(e.to_string()))?;
    match value {
        Value::Array(list) => Ok(list),
        Value::Object(mut fields) => match fields.remove("tasks") {
            Some(Value::Array(list)) => Ok(list),
            _ => Err(TasksError::NoList),
        },
        _ => Err(TasksError::NoList),
    }
}

/// The task `object` describes, `kind` when it names none.
fn task(object: &Map<String, Value>, origin: Origin, kind: Kind) -> Option<Task> {
    let label = object.get("label").and_then(Value::as_str)?.trim().to_string();
    let kind = match object.get("type").and_then(Value::as_str) {
        None => kind,
        Some("shell") => Kind::Shell,
        Some("process") => Kind::Process,
        Some(_) => return None,
    };
    let command = text_of(object.get("command")?)?;
    if label.is_empty() || command.trim().is_empty() {
        return None;
    }
    let args = match object.get("args") {
        Some(Value::Array(args)) => args.iter().filter_map(text_of).collect(),
        _ => Vec::new(),
    };
    let options = object.get("options").and_then(Value::as_object);
    let field = |name: &str| object.get(name).or_else(|| options?.get(name));
    let cwd = field("cwd").and_then(Value::as_str).map(str::to_string);
    let env = match field("env") {
        Some(Value::Object(env)) => env
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), text_of(value)?)))
            .collect(),
        _ => Vec::new(),
    };
    let run_on = object.get("runOptions").and_then(|options| options.get("runOn"));
    Some(Task {
        label,
        kind,
        command,
        args,
        cwd,
        env,
        sets_up_worktrees: run_on.and_then(Value::as_str) == Some("worktreeCreate"),
        origin,
    })
}

/// A string, a number or a flag as text, or the `value` of a quoted argument as VS Code writes one.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Object(fields) => fields.get("value").and_then(text_of),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
