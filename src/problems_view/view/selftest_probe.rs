//! What the self-test reads of the Problems panel of `view.rs` (E369).

use objc2::DefinedClass;

use crate::window::WindowController;

/// What the Problems panel of a window lists, through its filter.
#[derive(Debug)]
pub(crate) struct ProblemsShown {
    /// Each file as the panel names it, with the messages of its problems in order.
    pub(crate) files: Vec<(String, Vec<String>)>,
    /// The rows of the list, files and their open problems.
    pub(crate) rows: isize,
    /// The counts on the severity filter's segments.
    pub(crate) counts: Vec<String>,
}

/// What the Problems panel of `controller`'s window lists.
pub(crate) fn problems_shown(controller: &WindowController) -> Option<ProblemsShown> {
    let panel = crate::problems::panel_of(controller.context(), controller.id())?;
    let views = panel.ivars().views.get()?;
    let files = (panel.ivars().groups.borrow().iter())
        .map(|group| {
            let messages = group.problems.iter().map(|p| p.message.clone()).collect();
            (group.relative.clone(), messages)
        })
        .collect();
    let counts = (0..views.levels.segmentCount())
        .map(|segment| {
            views
                .levels
                .labelForSegment(segment)
                .map(|l| l.to_string())
                .unwrap_or_default()
        })
        .collect();
    Some(ProblemsShown {
        files,
        rows: views.outline.numberOfRows(),
        counts,
    })
}
