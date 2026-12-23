//! The self-test's hooks of `rows.rs`.

use super::*;

impl CiPanel {
    /// The titles of `key`'s context menu and whether each can be chosen, separators left out.
    pub(crate) fn menu_titles(&self, key: Key) -> Vec<(String, bool)> {
        self.menu_entries(key)
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Command { title, enabled, .. } => Some((title.to_string(), enabled)),
                Entry::Separator => None,
            })
            .collect()
    }
}
