//! What the self-test reads from and does with the folder sheet, kept out of its production code.

use super::*;

impl FolderBrowser {
    /// Chooses the selected folder, else the one shown, as "Anlegen" does.
    pub(crate) fn choose(&self) {
        self.choose_action(objc2::sel!(ideBrowseChoose:), None);
    }
}
