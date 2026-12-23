//! The open command palette and what it lists.

use std::rc::Rc;

use ide_core::Cancel;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSImage, NSImageView, NSResponder, NSTextField, NSView};
use objc2_foundation::NSObject;

/// What the palette lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What the entry shows.
    pub title: String,
    /// Words that find the entry too without showing, such as its name in the settings file.
    pub hidden: String,
    /// What it shows on the right, such as its shortcut, if anything.
    pub shortcut: String,
    /// What the palette hands back when the entry is chosen.
    pub tag: usize,
}

/// Supplies the icon of a result on the main thread, when its row is visible.
pub type ResultIcon = Rc<dyn Fn(usize) -> Option<Retained<NSImage>>>;

pub(crate) struct Grouped {
    pub(crate) cancel: Cancel,
    pub(crate) search: Rc<dyn Fn(String)>,
    pub(crate) query: Option<String>,
    pub(crate) headings: Vec<Option<Rc<str>>>,
    pub(crate) icon: Option<ResultIcon>,
    pub(crate) choose_when_ready: bool,
}

/// A row of the list and its labels.
pub(crate) struct Row {
    pub(crate) heading: Retained<NSTextField>,
    pub(crate) view: Retained<NSView>,
    pub(crate) title: Retained<NSTextField>,
    pub(crate) shortcut: Retained<NSTextField>,
    pub(crate) icon: Option<Retained<NSImageView>>,
}

/// The open palette.
pub(crate) struct Palette {
    pub(crate) root: Retained<NSView>,
    pub(crate) field: Retained<NSTextField>,
    pub(crate) rows: Vec<Row>,
    pub(crate) nothing: Retained<NSTextField>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) found: Vec<usize>,
    pub(crate) selected: usize,
    pub(crate) first: usize,
    pub(crate) chosen: Rc<dyn Fn(usize)>,
    pub(crate) grouped: Option<Grouped>,
    /// What had the keyboard before, which gets it back.
    pub(crate) previous: Option<Weak<NSResponder>>,
    /// The field holds its delegate weakly.
    pub(crate) _delegate: Retained<NSObject>,
}
