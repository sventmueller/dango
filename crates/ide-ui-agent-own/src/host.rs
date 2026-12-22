//! The app as the own agent reaches it: the language servers' diagnostics and tools, its settings pane and the
//! editors' unsaved files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use objc2::MainThreadMarker;

/// What the own agent (E6) needs of the app.
pub trait OwnAgentHost {
    /// The diagnostics the language servers published below `root`, for the own agent.
    fn agent_diagnostics(&self, root: &Path) -> Arc<dyn ide_agent::Diagnostics>;
    /// The language servers of the project at `root`, which the own agent's language tools ask; `None` where the
    /// app runs none, and the tools then say so.
    fn agent_language(&self, root: &Path, mtm: MainThreadMarker) -> Option<Arc<dyn ide_agent::LanguageTools>> {
        let _ = (root, mtm);
        None
    }
    /// Shows the settings' pane of the own agent.
    fn show_agent_settings(&self, mtm: MainThreadMarker);
    /// The files the editors show with unsaved changes, which the own agent never writes over; main thread only.
    fn unsaved_documents(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the own agent belongs to; once, before the first thread of it starts.
    pub fn install(OwnAgentHost);
    /// The app the own agent belongs to.
    pub(crate) fn host() expects "the agent tabs install the own agent's host before its first thread";
}
