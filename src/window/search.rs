//! The search panel (⌘⇧F): a field whose matches are listed grouped per file, searched off the main thread and shown as
//! they are found, and a replace field that replaces all of them, those of a file or those of a line. Open editors
//! with unsaved changes are searched in place of their files, and the matches on show follow changes on disk and in
//! those editors. The model decides, the panel draws, the controller runs the searches (E98).

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};

mod controller;
mod hierarchy;
pub(crate) use hierarchy::HierarchyPanels;
use ide_project::search_panel as model;
mod panel;
mod replace;
mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
mod views;

#[cfg(feature = "selftest")]
pub(crate) use model::LIMIT;
pub(crate) use model::Toggle;
use panel::SearchOutlineView;
pub(crate) use panel::SearchPanel;

/// How long typing must pause before a search starts.
const DEBOUNCE: Duration = Duration::from_millis(150);

/// How often a running search hands what it found to the main thread.
const FLUSH: Duration = Duration::from_millis(80);

/// How long files and unsaved texts must rest before the matches on show are searched again.
const REFRESH_DELAY: Duration = Duration::from_millis(500);

const RETURN_KEYS: [u16; 2] = [36, 76];
const ESCAPE_KEY: u16 = 53;
/// How far the rows move toward the leading edge from where a source list puts them.
const OUTDENT: f64 = 4.0;
/// The search panels of every window and the id the next one gets.
pub(crate) struct SearchPanels {
    pub(super) panels: RefCell<Vec<Weak<SearchPanel>>>,
    pub(super) next_id: std::cell::Cell<u64>,
}

impl Default for SearchPanels {
    fn default() -> Self {
        SearchPanels {
            panels: RefCell::new(Vec::new()),
            next_id: std::cell::Cell::new(1),
        }
    }
}

/// Files below `root` changed on disk, with `only_ignored` all of them where git ignores them: the searches of its
/// folder that show matches and could find them run again.
pub(crate) fn files_changed(root: &Path, only_ignored: bool) {
    for panel in open(crate::context::app().search_panels()) {
        let wanted = {
            let read = panel.read();
            read.root() == root && (!only_ignored || read.searches_ignored())
        };
        if wanted {
            panel.refresh_soon();
        }
    }
}

/// The unsaved text of `path` changed: the searches that show matches below its folder run again.
pub(crate) fn buffer_edited(path: &Path) {
    for panel in open(crate::context::app().search_panels()) {
        if path.starts_with(panel.read().root()) {
            panel.refresh_soon();
        }
    }
}

/// The search panels of `panels` whose windows are still open.
fn open(panels: &SearchPanels) -> Vec<Retained<SearchPanel>> {
    panels.panels.borrow().iter().filter_map(Weak::load).collect()
}

/// The panel of `panels` with `id`, if its window is still open.
fn panel(panels: &SearchPanels, id: u64) -> Option<Retained<SearchPanel>> {
    let mut open = panels.panels.borrow_mut();
    open.retain(|p| p.load().is_some());
    open.iter().filter_map(Weak::load).find(|p| p.ivars().id == id)
}
