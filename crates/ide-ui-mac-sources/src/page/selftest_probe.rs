//! What the self-test reads from the page, kept out of its production code.

use super::*;

impl SourcesPage {
    /// What the page was told last.
    pub(crate) fn shown(&self) -> Option<MacSources> {
        self.sources(MacSources::clone)
    }
}
