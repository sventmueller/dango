//! The self-test's hooks of `agents.rs`.

use super::*;

impl Agents {
    /// The titles of the "new session" menu, for the self-test.
    pub(crate) fn menu_titles(&self) -> Vec<String> {
        let owner = self.target.ivars().owner.upgrade();
        (owner.iter())
            .flat_map(|owner| owner.session_menu(&self.target).itemArray())
            .map(|i| {
                if i.isSeparatorItem() {
                    "—".to_string()
                } else {
                    i.title().to_string()
                }
            })
            .collect()
    }
}
