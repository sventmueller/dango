//! What the adapters share: the tools, tests and their outcomes, what to run and the commands for it.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    /// `cargo test`, read from libtest's text.
    Cargo,
    /// cargo-nextest, read from its libtest JSON as it goes.
    Nextest,
    /// `go test -json`.
    Go,
    /// pytest with Dango's plugin.
    Pytest,
    /// Vitest with Dango's reporter.
    Vitest,
    /// Jest with Dango's reporter.
    Jest,
    /// `bun test` with its JUnit report, directly or through the project's own runner.
    Bun,
}

/// Who a test is, apart from where its source is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TestId {
    /// The package, crate target or Go package it belongs to.
    pub package: String,
    /// The file it is in, where the tool says so.
    pub(crate) file: Option<PathBuf>,
    /// Its name as the tool writes it, parameters included, such as `tests::adds`, `TestTable/case_one`,
    /// `test_param[2]` or `math > adds`.
    pub name: String,
}

impl TestId {
    /// The file it is in, as the tool names it, where the tool says so.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

/// Where something is in the source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Location {
    pub path: PathBuf,
    /// The line, counted from 1.
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Test {
    pub id: TestId,
    /// Where it is, if the tool says.
    pub location: Option<Location>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    NotRun,
    /// It runs; only tools that report starts say so.
    Running,
    Passed,
    Failed,
    Skipped,
}

/// One test's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub id: TestId,
    pub(crate) state: State,
    /// The failure's or skip's message.
    pub(crate) message: Option<String>,
    /// Where the failing assert is, for a mark at its line.
    pub(crate) failure: Option<Location>,
    /// Where the test is, where the run says so.
    pub(crate) location: Option<Location>,
}

impl Report {
    pub fn state(&self) -> State {
        self.state
    }
}

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every test.
    All,
    Package(String),
    File(PathBuf),
    Test(TestId),
}

/// A command to start, in a folder, with variables beside the login shell's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The program, looked for on the PATH where it is no path.
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Variables it gets beside the environment.
    pub env: Vec<(String, String)>,
    /// A file the tool writes its results to, which [`Tool::reports`] reads in place of the output.
    pub results: Option<PathBuf>,
    /// Files to write before the command starts, such as Dango's pytest plugin or nextest's tool configuration.
    pub files: Vec<(PathBuf, String)>,
}

/// How to debug one test, with the same runtime, folder and environment as a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DebugTarget {
    /// A Rust test program, built with `build` (whose JSON names the executable), run with `args`.
    Native {
        build: Command,
        /// The name of the test program's Cargo target; empty where any will do.
        target: String,
        /// The test program's arguments.
        args: Vec<String>,
    },
    /// A Go package in Delve's test mode with `args`.
    Go {
        /// The package's folder.
        package: PathBuf,
        args: Vec<String>,
    },
    /// A Python module through debugpy, such as `pytest` with the test's node id.
    PythonModule {
        module: String,
        args: Vec<String>,
        cwd: PathBuf,
    },
    /// A Node program through js-debug: the test runner's entry with its filter.
    Node {
        /// The runner's resolved entry file.
        program: PathBuf,
        args: Vec<String>,
        cwd: PathBuf,
    },
}

/// `program` with `args` in `cwd`, without variables or a results file.
pub(crate) fn command(program: &str, args: &[&str], cwd: &Path) -> Command {
    Command {
        program: program.to_string(),
        args: args.iter().map(|a| (*a).to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
        results: None,
        files: Vec::new(),
    }
}

/// `"file:line"` or `"file:line:column"` at the end of `text`, as panics and stack frames name a place.
pub(crate) fn place(text: &str, root: &Path) -> Option<Location> {
    let text = text.trim().trim_end_matches(')').trim_end_matches(':');
    let mut parts = text.rsplitn(3, ':');
    let last = parts.next()?;
    let middle = parts.next()?;
    let (file, line) = match (middle.parse::<u32>(), parts.next()) {
        (Ok(line), Some(file)) => (file, line),
        _ => (middle, last.parse().ok()?),
    };
    let file = file.rsplit(['(', ' ']).next().unwrap_or(file);
    if file.is_empty() {
        return None;
    }
    let path = Path::new(file);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    Some(Location { path, line })
}

/// The regular-expression form of `text`, for a filter that must match one name exactly.
pub(crate) fn escaped(text: &str) -> String {
    text.chars()
        .map(|c| {
            if "\\.+*?()|[]{}^$".contains(c) {
                format!("\\{c}")
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Why an output is no list of tests.
#[derive(Debug)]
pub enum NoList {
    /// What should be the list, or a part of it, does not read as one.
    Unreadable(serde_json::Error),
    /// No list is among what the tool printed.
    Missing,
}

impl std::fmt::Display for NoList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoList::Unreadable(error) => error.fmt(f),
            NoList::Missing => f.write_str("the output holds no list of tests"),
        }
    }
}

impl std::error::Error for NoList {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NoList::Unreadable(error) => Some(error),
            NoList::Missing => None,
        }
    }
}

/// The event on `line` of a tool's output; `None` for the text tools print among their events.
pub(crate) fn event<T: serde::de::DeserializeOwned>(line: &str) -> Result<Option<T>, serde_json::Error> {
    if !line.starts_with('{') {
        return Ok(None);
    }
    serde_json::from_str(line).map(Some)
}

/// Every event of a listing's `output`.
pub(crate) fn events<T: serde::de::DeserializeOwned>(output: &str) -> Result<Vec<T>, NoList> {
    output
        .lines()
        .filter_map(|line| event(line).transpose())
        .collect::<Result<_, _>>()
        .map_err(NoList::Unreadable)
}
