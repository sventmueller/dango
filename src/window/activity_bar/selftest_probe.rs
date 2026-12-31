//! What the self-test reads from and does with the parts of `activity_bar.rs`, kept out of its production code.

use super::*;

impl ActivityBar {
    pub(crate) fn tip(&self, panel: Panel) -> Option<String> {
        let (_, button) = self.buttons.iter().find(|(p, _)| *p == panel)?;
        button.toolTip().map(|tip| tip.to_string())
    }

    /// How many marks show on the symbols.
    pub(crate) fn marks(&self) -> usize {
        self.buttons
            .iter()
            .flat_map(|(_, button)| button.subviews().to_vec())
            .filter(|view| view.downcast_ref::<objc2_app_kit::NSBox>().is_some() && !view.isHidden())
            .count()
    }

    pub(crate) fn menu_of(&self, panel: Panel) -> Option<Retained<NSMenu>> {
        let (_, button) = self.buttons.iter().find(|(p, _)| *p == panel)?;
        button.menu()
    }

    pub(crate) fn shown(&self) -> Vec<Panel> {
        self.buttons
            .iter()
            .filter(|(_, button)| !button.isHidden())
            .map(|(panel, _)| *panel)
            .collect()
    }

    pub(crate) fn enabled(&self) -> Vec<Panel> {
        self.buttons
            .iter()
            .filter(|(_, button)| button.isEnabled())
            .map(|(panel, _)| *panel)
            .collect()
    }

    /// Whether the line under the workspaces' symbol shows.
    pub(crate) fn rule_shown(&self) -> bool {
        !self.rule.isHidden()
    }

    /// The number beside `panel`'s symbol, while it shows.
    pub(crate) fn count_of(&self, panel: Panel) -> Option<String> {
        let (_, count) = self.counts.iter().find(|(owner, _)| *owner == panel)?;
        (!count.isHidden()).then(|| count.stringValue().to_string())
    }

    pub(crate) fn button_count(&self) -> usize {
        self.buttons.len() + 1
    }
}
