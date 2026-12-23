//! The views of a Markdown document's format bar.

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2_app_kit::{NSButton, NSControl, NSTextField, NSView};

/// The format bar, hidden while no Markdown document is in front.
pub struct FormatBar {
    pub view: Retained<NSView>,
    pub(crate) title: Retained<NSTextField>,
    /// The format controls, which a document that cannot be edited greys out.
    pub(crate) controls: Vec<Retained<NSControl>>,
    pub(crate) preview: Retained<NSButton>,
    pub(crate) target: Retained<NSObject>,
    /// The bar's height, none while it is hidden.
    pub(crate) height: Retained<objc2_app_kit::NSLayoutConstraint>,
}
