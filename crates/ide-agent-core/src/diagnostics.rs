//! The language servers' diagnostics as an agent's tools read them, without the agent: the editor publishes them, the
//! own agent (`ide-agent`) reads them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// An error.
    Error,
    /// A warning.
    Warning,
    /// Information.
    Info,
    /// A hint.
    Hint,
}

/// A problem a language server reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// The file.
    pub path: PathBuf,
    /// The line, counted from 1.
    pub line: u32,
    /// The column, counted from 1.
    pub column: u32,
    /// How serious it is.
    pub severity: Severity,
    /// What the server says.
    pub message: String,
    /// The server or linter that reports it.
    pub source: Option<String>,
}

/// The language servers' diagnostics, as the app knows them.
pub trait Diagnostics: Send + Sync {
    /// The problems in `path`, or in every file the servers report on; `None` while no server runs for the project.
    fn diagnostics(&self, path: Option<&Path>) -> Option<Vec<Diagnostic>>;
}
