//! The editor's language servers as the workspace holds them for the language tools.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ide_agent_core::language::LanguageTools;
use ide_core::LockRepairing;

/// The language servers of the workspace and the code actions their last listing offered.
#[derive(Clone)]
pub(crate) struct Language {
    pub(crate) tools: Arc<dyn LanguageTools>,
    listed: Arc<Mutex<Vec<Listed>>>,
}

/// A code action as the policy judges applying it.
#[derive(Debug, Clone)]
pub(crate) struct Listed {
    pub(crate) id: u64,
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) command: Option<String>,
}

impl Language {
    pub(crate) fn new(tools: Arc<dyn LanguageTools>) -> Language {
        Language {
            tools,
            listed: Arc::default(),
        }
    }

    /// Keeps `actions` as the last listing, whose ids the model names next.
    pub(crate) fn list(&self, actions: Vec<Listed>) {
        *self.listed.lock_or_reset("listed code actions") = actions;
    }

    pub(crate) fn listed(&self, id: u64) -> Option<Listed> {
        self.listed
            .lock_or_reset("listed code actions")
            .iter()
            .find(|l| l.id == id)
            .cloned()
    }
}
