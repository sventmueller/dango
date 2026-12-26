//! Opening files in a window's tabs: at the front, as a preview, or in a pane beside what shows.

use std::path::Path;

use ide_core::settings::{Settings, keys};

use super::Tabs;
use crate::window::TabId;
use crate::window::panes::Side;

impl Tabs<'_> {
    /// Opens `path` in a new pane at `side` of the document in front, as the folder tree's "Daneben öffnen" and
    /// "Darunter öffnen" do; a file already open comes to the front where it is.
    pub(crate) fn open_file_beside(&self, path: &Path, side: Side) {
        if let Some(id) = self.showing_file(path) {
            self.select(id);
            return;
        }
        match self.selected() {
            Some(anchor) => self.open_split(anchor, side, || self.open_file(path)),
            None => self.open_file(path),
        }
        self.settle_split();
    }

    /// Opens `path` in the pane numbered `number` of the tab in front, or in a window tab of its own without one.
    pub(crate) fn open_file_in_pane(&self, path: &Path, number: Option<usize>) {
        if let Some(id) = self.showing_file(path) {
            self.select(id);
            return;
        }
        let front = self.current();
        let pane = front
            .as_ref()
            .and_then(|tab| Some((tab, tab.panes.by_number(number?)?)));
        match pane {
            Some((tab, pane)) => self.open_into(tab, pane, || self.open_file(path)),
            None => self.in_window_tab_of_its_own(|| self.open_file(path)),
        }
        self.settle_split();
    }

    /// Opens `path` in an editor tab, or selects the tab that has it and keeps it if it is the preview tab; a PDF,
    /// a picture, a media file or an office document opens in a tab that shows it.
    pub(crate) fn open_file(&self, path: &Path) {
        if ide_ui_preview::is_document(path)
            && ide_ui_preview::open_document(self.controller.handle().id(), path, false)
        {
            return;
        }
        if let Some(id) = self.showing_file(path) {
            self.keep(id);
            self.select(id);
            return;
        }
        self.open_editor(path, false);
    }

    /// Opens `path` in the preview tab, as a single click in the folder tree does, or selects the tab that has it.
    pub(crate) fn preview_file(&self, path: &Path) {
        if ide_ui_preview::is_document(path) && ide_ui_preview::open_document(self.controller.handle().id(), path, true)
        {
            return;
        }
        if self.select_key(&path.to_string_lossy()) {
            return;
        }
        self.open_editor(path, true);
    }

    fn open_editor(&self, path: &Path, preview: bool) {
        let size = Settings::load_user().get(&keys::FONT_SIZE);
        crate::editor::open_tab(self.controller.context().editor(), self.controller, path, size, preview);
    }

    fn showing_file(&self, path: &Path) -> Option<TabId> {
        self.with_key(&path.to_string_lossy())
    }
}
