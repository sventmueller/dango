//! Finding in a window's folder: Open Quickly, the project search, the call and type hierarchies, and the files panel's
//! tree they reveal into.

use objc2::MainThreadOnly;

use super::Folder;
use crate::window::{Panel, quick_open::QuickOpenPanel};

impl Folder<'_> {
    /// Shows Open Quickly with `query` in it, once the folder is read.
    pub(in crate::window) fn show_quick_open(&self, query: &'static str) {
        self.when_ready(move |controller| controller.folder().open_quick_open(query));
    }

    fn open_quick_open(&self, query: &str) {
        let Some(root) = self.project_root() else {
            return;
        };
        let Some(window) = self.controller.window() else { return };
        let panel = self
            .state
            .quick_open
            .borrow_mut()
            .get_or_insert_with(|| QuickOpenPanel::new(self.controller.mtm(), self.controller, root))
            .clone();
        panel.show(&window, query);
    }

    /// Shows the search panel with the keyboard focus in its field (⌘⇧F).
    pub(crate) fn show_search(&self) {
        if self.is_loading() {
            self.controller.sidebar().activate_panel(Panel::Search);
        }
        self.when_ready(|controller| controller.folder().open_search());
    }

    fn open_search(&self) {
        let Some(search) = self.state.search.borrow().clone() else {
            return;
        };
        self.controller.sidebar().activate_panel(Panel::Search);
        search.focus();
    }

    /// Puts the keyboard focus into the search panel's field, or the tree of a hierarchy on show; whether there is one.
    pub(in crate::window) fn focus_search(&self) -> bool {
        let Some(search) = self.state.search.borrow().clone() else {
            return false;
        };
        search.focus_shown();
        true
    }

    /// Shows `hierarchy` in the search panel in place of the text search (E85).
    pub(crate) fn show_hierarchy(&self, hierarchy: ide_ui_lsp::Hierarchy) {
        self.when_ready(move |controller| controller.folder().open_hierarchy(hierarchy));
    }

    fn open_hierarchy(&self, hierarchy: ide_ui_lsp::Hierarchy) {
        let Some(search) = self.state.search.borrow().clone() else {
            return;
        };
        self.controller.sidebar().activate_panel(Panel::Search);
        search.show_hierarchy(self.controller.context().hierarchy_panels(), hierarchy);
    }

    /// Asks the folder's index for up to `limit` files matching `query`; `answer` runs on another thread, once the folder is
    /// read.
    pub(crate) fn query_files(
        &self,
        query: &str,
        limit: usize,
        answer: impl FnOnce(Vec<ide_project::Hit>) + Send + 'static,
    ) {
        let query = query.to_owned();
        self.when_ready(move |controller| {
            let workspace = controller.folder().state.workspace.borrow();
            if let Some(quick_open) = workspace.as_ref().and_then(|p| p.quick_open()) {
                quick_open.query(&query, limit, answer);
            }
        });
    }
}
