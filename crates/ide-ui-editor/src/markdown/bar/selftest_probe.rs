//! What the self-test reads from and does with the format bar, kept out of its production code.

use objc2::ClassType;

use super::*;

impl FormatBar {
    /// The bar's title while it shows.
    pub fn shown_title(&self) -> Option<String> {
        (!self.view.isHidden()).then(|| self.title.stringValue().to_string())
    }

    /// The button that runs `command`, as the bar shows it.
    pub fn button_of(&self, command: Command) -> Option<Retained<NSButton>> {
        if command == Command::Preview {
            return Some(self.preview.clone());
        }
        self.controls
            .iter()
            .filter_map(|control| control.downcast_ref::<NSButton>())
            .find(|button| button.tag() == command as isize && !button.isKindOfClass(NSPopUpButton::class()))
            .map(objc2::rc::Retained::from)
    }

    /// The entries of the export menu, by title, and whether the menu can be opened.
    #[cfg(feature = "export")]
    pub fn export_entries(&self) -> (Vec<String>, bool) {
        let title = Menu::Export.title();
        let mut views = vec![self.view.clone()];
        while let Some(view) = views.pop() {
            if let Some(popup) = view.downcast_ref::<NSPopUpButton>()
                && popup.toolTip().is_some_and(|tip| tip.to_string() == title)
            {
                let entries = popup
                    .itemArray()
                    .iter()
                    .skip(1)
                    .map(|item| item.title().to_string())
                    .collect();
                return (entries, popup.isEnabled());
            }
            views.extend(view.subviews().iter());
        }
        (Vec::new(), false)
    }
}
