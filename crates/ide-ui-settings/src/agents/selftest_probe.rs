//! What the self-test reads from and does with the parts of `agents.rs`, kept out of its production code.

use objc2_app_kit::NSPanel;

use super::*;

/// The texts and button titles in `view`, in order, for the self-test.
pub(super) fn texts(view: &NSView) -> Vec<String> {
    if let Some(label) = view.downcast_ref::<NSTextField>() {
        return vec![label.stringValue().to_string()];
    }
    if let Some(button) = view.downcast_ref::<NSButton>() {
        return vec![format!("[{}]", button.title())];
    }
    let children = match view.downcast_ref::<NSStackView>() {
        Some(stack) => stack.arrangedSubviews(),
        None => view.subviews(),
    };
    children.iter().flat_map(|child| texts(&child)).collect()
}

/// The registry window and the ids it lists, for the self-test.
pub(crate) fn register_window() -> Option<(Retained<NSPanel>, Vec<String>)> {
    let state = crate::host::host().state();
    let registry = &state.agent_registry;
    let panel = registry.window.borrow().clone()?;
    let ids = registry.shown.borrow().clone();
    Some((panel, ids))
}

/// Opens the registry window as its button does, for the self-test.
pub(crate) fn open_register(target: &AgentsSettings) {
    show_register(&crate::host::host().state(), target);
}

impl AgentsSettings {
    /// The list of Claude's stored rules, for the self-test.
    pub(crate) fn stored_rules(&self) -> Retained<super::super::stored_rules::StoredRules> {
        self.ivars().rules.clone()
    }

    /// Which agents the switches say new tabs offer, for the self-test.
    pub(crate) fn offers(&self) -> Vec<(String, bool)> {
        let offers = self.ivars().offers.borrow();
        offers
            .iter()
            .map(|(id, switch)| (id.clone(), switch.state() != 0))
            .collect()
    }

    /// What the tab shows, line by line, for the self-test.
    pub(crate) fn lines(&self) -> Vec<String> {
        let groups = [self.ivars().agents.get(), self.ivars().register.get()];
        groups
            .into_iter()
            .flatten()
            .flat_map(|group| group.arrangedSubviews().to_vec())
            .filter(|line| line.downcast_ref::<NSStackView>().is_some())
            .map(|line| texts(&line).join(" "))
            .collect()
    }
}
