//! What the panels of a window's folder have in common beside their own state: which window and folder they are of, and
//! the parts of their pages that are built alike.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSColor, NSLayoutConstraintOrientation, NSLayoutPriorityDefaultLow, NSMenuDelegate, NSOutlineView, NSScrollView,
    NSStackView, NSTextField, NSView,
};

use super::{Nesting, PanelOutline, TreeOwner, header_row, source_list_outline, tree_rows};
use crate::source::OutlineSource;
use crate::util::{context_menu, ns};
use crate::workbench::workspace_of;
use crate::workspace_host::{WindowId, Workspace};

/// A panel's own number, its window and folder, and the remote workspace `R` whose copy the folder is.
#[derive(Debug)]
pub struct PanelFolder<R> {
    pub id: u64,
    pub window: WindowId,
    pub root: PathBuf,
    pub remote: Option<Rc<R>>,
}

impl<R> PanelFolder<R> {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn remote(&self) -> Option<&Rc<R>> {
        self.remote.as_ref()
    }

    /// The workspace of the window, unless it closed.
    pub fn workspace(&self) -> Option<Workspace> {
        Workspace::open(workspace_of(self.window))
    }
}

/// The row of a panel's title `controls`, in their order.
pub fn header_of(mtm: MainThreadMarker, controls: &[&NSView]) -> Retained<NSStackView> {
    let row = header_row(mtm);
    for control in controls {
        row.addArrangedSubview(control);
    }
    row
}

/// The source list of `owner`'s rows with one column `id`, named `name` for VoiceOver, whose context menu `owner` fills,
/// and the scroll view that shows it.
pub fn tree_list<O: TreeOwner + NSMenuDelegate + Message>(
    owner: &O,
    nesting: Nesting,
    id: &str,
    name: &str,
) -> (Retained<NSOutlineView>, Retained<NSScrollView>) {
    let mtm = owner.mtm();
    let list: Retained<NSOutlineView> = PanelOutline::new(mtm, nesting).into_super();
    let scroll = source_list_outline(mtm, &list, id, name);
    OutlineSource::attach(&list, owner, tree_rows());
    context_menu(mtm, &list, owner);
    (list, scroll)
}

/// An empty line of `size` for what a panel says above its list, wrapped to the sidebar's width so that it never holds
/// the sidebar wider.
pub fn note_line(mtm: MainThreadMarker, size: f64) -> Retained<NSTextField> {
    let note = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    crate::ui_size::set_system_font(&note, size);
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.setContentCompressionResistancePriority_forOrientation(
        NSLayoutPriorityDefaultLow,
        NSLayoutConstraintOrientation::Horizontal,
    );
    note
}
