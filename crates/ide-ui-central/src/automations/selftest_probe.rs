//! What the self-test does with the automations beside the conversation, kept out of their production code.

use super::*;

impl AutomationsView {
    pub(crate) fn list(&self) -> &OverviewView {
        &self.ivars().list
    }

    pub(crate) fn pick_filter(&self, filter: usize) {
        if let Some((menu, _)) = self.ivars().menus.get() {
            form::choose(menu, filter);
            self.take_choice();
        }
    }
}
