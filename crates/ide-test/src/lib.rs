//! Finding, running and debugging tests (E110): one adapter per tool — `cargo test`, cargo-nextest, Go, pytest,
//! Vitest, Jest and `bun test` — that says which commands to run and reads what they print. A test's identity (package, file,
//! name with its parameters) is kept apart from where it is in the source, which a test may not have. Only stable
//! outputs are read, but for nextest's libtest JSON, which nextest still calls experimental; the crate starts no
//! processes itself, the app runs the commands through its supervisor. A run's output that grows is read with a
//! [`Reading`], which parses each line once and names the reports that changed.
//!
//! ```
//! use ide_test::{Scope, Tool};
//!
//! let root = std::path::Path::new("/tmp/project");
//! let run = Tool::Go.run(root, &Scope::All, None);
//! assert_eq!(run.program, "go");
//! assert!(run.args.contains(&"-json".to_string()));
//! let reports = Tool::Go.reports(root, r#"{"Action":"pass","Package":"example.com/m","Test":"TestA"}"#);
//! assert_eq!(reports[0].id.name, "TestA");
//! ```

#![forbid(unsafe_code)]

pub mod board;
mod bun;
mod cargo;
mod changes;
pub mod coverage;
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
mod go;
mod js;
mod nextest;
mod pytest;
mod reading;
mod source;
mod types;

use std::path::{Path, PathBuf};

use ide_core::diag::unless_missing;

pub use reading::Reading;
pub use types::{Command, DebugTarget, Location, NoList, Report, Scope, State, Test, TestId, Tool};
pub(crate) use types::{command, escaped, event, events, place};

const LOOKING: &str = "looking for a project's test tools";

/// How deep below the project's folder a tool's own folder is looked for, as in `backend/` or `tools/gg/`.
const TOOL_DEPTH: usize = 2;

/// Folders that hold no project of their own: dependencies, build output and test data.
const NOT_PROJECTS: [&str; 7] = [
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    "testdata",
    "fixtures",
];

/// Whether `path` is named as a tool names its test files: Go's `*_test.go`, pytest's `test_*.py` and `*_test.py`, the
/// JavaScript runners' `*.test.ts` and kin. Rust's tests may stand in any file, which only its text tells
/// ([`board::in_source`]).
pub fn named_as_test(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("go") => name.ends_with("_test.go"),
        Some("py") => name.starts_with("test_") || name.ends_with("_test.py"),
        _ => bun::is_test_file(name),
    }
}

/// The tools whose tests the project at `root` has, each with the folder its commands run in, the ones found on
/// `path` taken into account: cargo-nextest in place of `cargo test` where it is installed. A tool whose files are
/// not in `root` itself is looked for in its subfolders, the shallowest first, so a repository with its Go module
/// in `backend/` has its tests; a tool runs in one folder only.
pub fn tools(root: &Path, path: Option<&str>) -> Vec<(Tool, PathBuf)> {
    let mut out: Vec<(Tool, PathBuf)> = Vec::new();
    let mut level = vec![root.to_path_buf()];
    for depth in 0..=TOOL_DEPTH {
        for folder in &level {
            for tool in tools_in(folder, path) {
                if !out.iter().any(|(known, _)| *known == tool) {
                    out.push((tool, folder.clone()));
                }
            }
        }
        if depth < TOOL_DEPTH {
            level = level.iter().flat_map(|folder| subfolders(folder)).collect();
        }
    }
    out
}

/// The folders in `folder` that may hold a project, in name order.
fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let entries = unless_missing(LOOKING, folder, std::fs::read_dir(folder));
    let mut out: Vec<PathBuf> = entries
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !NOT_PROJECTS.contains(&name.as_ref())
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// The tools whose files are in `folder` itself.
fn tools_in(root: &Path, path: Option<&str>) -> Vec<Tool> {
    let on_path = |name: &str| on_path(path, name);
    let mut out = Vec::new();
    if root.join("Cargo.toml").is_file() {
        out.push(if on_path("cargo-nextest") {
            Tool::Nextest
        } else {
            Tool::Cargo
        });
    }
    if root.join("go.mod").is_file() {
        out.push(Tool::Go);
    }
    if ["pytest.ini", "conftest.py", "pyproject.toml", "setup.cfg", "tox.ini"]
        .iter()
        .any(|f| root.join(f).is_file())
    {
        out.push(Tool::Pytest);
    }
    let package = js::package_json(root).unwrap_or_default();
    if package.contains("\"vitest\"") {
        out.push(Tool::Vitest);
    }
    if package.contains("\"jest\"") {
        out.push(Tool::Jest);
    }
    if bun::found(root) {
        out.push(Tool::Bun);
    }
    out
}

/// Whether the program `name` is in a folder of `path`, a PATH.
fn on_path(path: Option<&str>, name: &str) -> bool {
    path.is_some_and(|p| p.split(':').any(|d| Path::new(d).join(name).is_file()))
}

impl Tool {
    /// Every tool the panel knows.
    pub const ALL: [Tool; 7] = [
        Tool::Cargo,
        Tool::Nextest,
        Tool::Go,
        Tool::Pytest,
        Tool::Vitest,
        Tool::Jest,
        Tool::Bun,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Cargo => "cargo test",
            Tool::Nextest => "cargo-nextest",
            Tool::Go => "go test",
            Tool::Pytest => "pytest",
            Tool::Vitest => "Vitest",
            Tool::Jest => "Jest",
            Tool::Bun => "bun test",
        }
    }

    /// Whether a run reports each test as it starts; without, the panel shows the whole run as running. Every
    /// tool's output reads as the reports of the tests that ended so far.
    pub(crate) fn reports_starts(self) -> bool {
        !matches!(self, Tool::Cargo | Tool::Bun)
    }

    /// Whether listing builds the project, which `cargo test -- --list` and `cargo nextest list` do for every test
    /// program while holding Cargo's lock, so that the panel lists on request only and finds the tests in the
    /// sources until then ([`Tool::from_source`]).
    pub fn lists_by_building(self) -> bool {
        matches!(self, Tool::Cargo | Tool::Nextest)
    }

    /// The tests the sources of the project at `root` show for a tool that lists by building, read without
    /// building: a stand-in until a listing or a run names them.
    pub fn from_source(self, root: &Path) -> Vec<Test> {
        match self {
            Tool::Cargo | Tool::Nextest => source::tests(self, root),
            Tool::Go | Tool::Pytest | Tool::Vitest | Tool::Jest | Tool::Bun => Vec::new(),
        }
    }

    /// The command that lists the tests of the project at `root`; `scratch` is a folder for files the command needs.
    pub fn list(self, root: &Path, scratch: &Path) -> Command {
        match self {
            Tool::Cargo => cargo::list(root),
            Tool::Nextest => nextest::list(root),
            Tool::Go => go::list(root),
            Tool::Pytest => pytest::list(root, scratch),
            Tool::Vitest => js::vitest_list(root),
            Tool::Jest => js::jest_list(root),
            Tool::Bun => bun::list(root, scratch),
        }
    }

    /// The tests the listing `output` names, as [`Tool::listed`] reads them; none, with a report, where it is no list.
    pub fn tests(self, root: &Path, output: &str) -> Vec<Test> {
        self.listed(root, output).unwrap_or_else(|why| {
            ide_core::diag::report("reading a list of tests", format!("{}: {why}", self.name()));
            Vec::new()
        })
    }

    /// The tests the listing `output` names, for pytest the contents of the results file, or why it is no list of the
    /// tool's.
    pub fn listed(self, root: &Path, output: &str) -> Result<Vec<Test>, NoList> {
        Ok(match self {
            Tool::Cargo => cargo::tests(output),
            Tool::Nextest => nextest::tests(output)?,
            Tool::Go => go::tests(output)?,
            Tool::Pytest => pytest::tests(root, output)?,
            Tool::Vitest => js::vitest_tests(output)?,
            Tool::Jest => js::jest_tests(output),
            Tool::Bun => bun::tests(root, output),
        })
    }

    /// The command that runs `scope` of the project at `root`; `scratch` is a folder for files the command needs.
    pub fn run(self, root: &Path, scope: &Scope, scratch: Option<&Path>) -> Command {
        let scratch = scratch.map_or_else(std::env::temp_dir, Path::to_path_buf);
        match self {
            Tool::Cargo => cargo::run(root, scope),
            Tool::Nextest => nextest::run(root, scope),
            Tool::Go => go::run(root, scope),
            Tool::Pytest => pytest::run(root, scope, &scratch),
            Tool::Vitest => js::vitest_run(root, scope, &scratch),
            Tool::Jest => js::jest_run(root, scope, &scratch),
            Tool::Bun => bun::run(root, scope, &scratch),
        }
    }

    /// The outcomes in what a run printed, or in its results file where [`Command::results`] names one; a
    /// [`Reading`] reads the same as it grows.
    pub fn reports(self, root: &Path, output: &str) -> Vec<Report> {
        let mut reading = Reading::new(self, root);
        reading.feed(output);
        reading.end();
        reading.reports()
    }

    /// What a run printed as a person reads it: the events a tool prints in JSON give way to the text they carry,
    /// and what is no event, such as a build's errors, stays.
    pub fn readable(self, output: &str) -> String {
        match self {
            Tool::Go => go::readable(output),
            Tool::Nextest => nextest::readable(output),
            _ => output.to_string(),
        }
    }

    /// How to debug `test` of the project at `root`; `None` for bun, whose inspector speaks WebKit's protocol,
    /// which the Node debug adapter does not.
    pub fn debug(self, root: &Path, test: &TestId) -> Option<DebugTarget> {
        Some(match self {
            Tool::Cargo | Tool::Nextest => cargo::debug(root, test, self == Tool::Nextest),
            Tool::Go => go::debug(root, test),
            Tool::Pytest => pytest::debug(root, test),
            Tool::Vitest => js::vitest_debug(root, test),
            Tool::Jest => js::jest_debug(root, test),
            Tool::Bun => return None,
        })
    }
}

#[cfg(test)]
mod tests;
