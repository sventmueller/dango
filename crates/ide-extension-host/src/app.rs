//! What the app tells extensions and hears from them.

use std::path::Path;

use ide_extension_wire::Status;
use ide_extensions::ExtensionId;
use serde_json::{Value, json};

use crate::rights::Request;

/// What extensions may do in a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The user trusted it (E22).
    Trusted,
    Untrusted,
    /// It lies on a server, where no code of extensions runs (E553).
    Remote,
}

/// The settings an extension asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsQuery {
    /// `lsp` for those of a language server, `language` for those of a language.
    pub category: String,
    /// The server's or language's name.
    pub key: Option<String>,
    /// The file they are for as the extension names it, relative to the project or with its whole path; empty for none.
    pub path: String,
}

impl SettingsQuery {
    /// What stands in where the user set nothing.
    pub(crate) fn default(&self) -> Value {
        if self.category == "language" {
            json!({"tab_size": 4})
        } else {
            json!({})
        }
    }
}

/// The app around the extensions. It is called on worker threads, on several at once, and never with a lock held.
pub trait App: Send + Sync {
    /// Whether code of extensions may run for the folder; asked anew for every step.
    fn access(&self, workspace: &Path) -> Access;

    /// The login shell's environment (E10).
    fn environment(&self) -> Vec<(String, String)>;

    /// The user's settings for `query`: for `lsp` an object that may have `binary`, `initialization_options` and
    /// `settings`, for `language` one with `tab_size`; null where there are none.
    fn settings(&self, workspace: &Path, query: &SettingsQuery) -> Value;

    /// How far the installation of `server` got.
    fn status(&self, extension: &ExtensionId, server: &str, status: &Status);

    /// Something waits for the user's rights; [`Extensions::decide`](crate::Extensions::decide) answers it. Returns at
    /// once.
    fn ask(&self, request: Request);

    /// The extension lost a right or is to stop: the app ends the language servers it started for it.
    fn stop(&self, extension: &ExtensionId);
}
