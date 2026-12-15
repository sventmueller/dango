//! Test coverage in the editors (E350): the lines the panel's last run with coverage ran, for the line number column,
//! grey once the file changed since the run, and nothing while the user hides them.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ide_test::coverage::Lines;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_editor::EditorTextView;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::NSButton;

use crate::panel::TestsPanel;

mod list;
mod shown;

pub(crate) use list::CoverageList;
pub(crate) use shown::{Pending, Shown};

/// What a Tests panel holds of coverage: the report, its list, and the header's button that runs with coverage.
pub(crate) struct PanelCoverage {
    pub(crate) shown: RefCell<Shown>,
    pub(crate) list: Retained<CoverageList>,
    pub(crate) run: RefCell<Option<Retained<NSButton>>>,
}

impl PanelCoverage {
    pub(crate) fn new(mtm: MainThreadMarker, panel: u64) -> PanelCoverage {
        PanelCoverage {
            shown: RefCell::new(Shown::default()),
            list: CoverageList::new(mtm, panel),
            run: RefCell::new(None),
        }
    }
}

/// The lines of one editor's file, as the column draws them.
struct Marks {
    lines: Rc<Lines>,
    stale: bool,
}

impl ide_ui_editor::LineCoverage for Marks {
    fn at(&self, line: usize) -> Option<bool> {
        self.lines.at(u32::try_from(line + 1).ok()?)
    }

    fn stale(&self) -> bool {
        self.stale
    }
}

/// The lines the last run with coverage of the panel of `editor`'s window ran in its file, unless the user hid them.
pub fn coverage_marks(state: &crate::State, editor: &EditorTextView) -> Option<Box<dyn ide_ui_editor::LineCoverage>> {
    let panel = crate::of(state, Workspace::open(editor.workspace_id())?)?;
    let (path, revision, dirty) = {
        let document = editor.document();
        (document.path()?.to_path_buf(), document.revision(), document.is_dirty())
    };
    let (lines, stale, turned) = {
        let mut shown = panel.ivars().coverage.shown.borrow_mut();
        let written = shown.written(&path);
        shown.lines_of(&path, revision, dirty, || written)?
    };
    if turned {
        ide_ui_editor::redraw_gutter(editor);
    }
    Some(Box::new(Marks { lines, stale }))
}

/// The panel's coverage changed or was hidden: the editors of its folder draw their column again.
pub(crate) fn redraw(panel: &TestsPanel) {
    for editor in ide_ui_editor::all_editors() {
        let inside = editor
            .document()
            .path()
            .is_some_and(|path: &Path| path.starts_with(panel.root()));
        if inside {
            ide_ui_editor::redraw_gutter(&editor);
        }
    }
}
