//! Test coverage in the Tests panel (E350): what its last run with coverage found, and the list that shows it.

use std::cell::RefCell;

use ide_ui_common::workspace_host::WindowId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSButton;

mod list;
mod shown;

pub(crate) use list::CoverageList;
pub(crate) use shown::{Pending, Shown};

/// What a Tests panel shows of coverage: its list and the header's button that runs with coverage.
pub(crate) struct PanelCoverage {
    pub(crate) list: Retained<CoverageList>,
    pub(crate) run: RefCell<Option<Retained<NSButton>>>,
}

impl PanelCoverage {
    pub(crate) fn new(mtm: MainThreadMarker, window: WindowId, editor: &ide_ui_editor::State) -> PanelCoverage {
        PanelCoverage {
            list: CoverageList::new(mtm, window, editor),
            run: RefCell::new(None),
        }
    }
}
