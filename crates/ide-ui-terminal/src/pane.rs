//! The column of a session's pane: the view, and the parts above and below it, each added the first time it is needed
//! rather than with every session.

use std::cell::OnceCell;

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::{
    NSLayoutConstraintOrientation, NSStackView, NSStackViewDistribution, NSUserInterfaceLayoutOrientation, NSView,
};

use crate::view::TerminalView;
use ide_ui_common::util::pin_sides;

/// Where a part goes in the pane's column.
pub(crate) enum Place {
    /// Above everything, as the find bar.
    Top,
    /// Right above the view, as the notice.
    AboveView,
    /// Below the view, as the input field.
    Bottom,
}

#[derive(Default)]
pub(crate) struct Pane {
    /// Held weakly, as the column holds the view.
    column: OnceCell<Weak<NSStackView>>,
}

impl Pane {
    /// The column of `view`'s pane, which shows the view alone until a part above or below it is needed; the view
    /// takes the height they leave.
    pub(crate) fn assemble(&self, view: &TerminalView, mtm: MainThreadMarker) -> Retained<NSView> {
        let column = NSStackView::new(mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setDistribution(NSStackViewDistribution::Fill);
        column.setSpacing(ide_ui_common::style::space::NONE);
        column.addArrangedSubview(view);
        pin_sides(view, &column, 0.0);
        let _ = self.column.set(Weak::from(&*column));
        view.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
        view.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
        view.ivars().field.update(view);
        column.into_super()
    }

    /// Puts `part` into the column of `view`'s pane at `place`.
    pub(crate) fn add(&self, view: &TerminalView, part: &NSView, place: Place) {
        let Some(column) = self.column.get().and_then(Weak::load) else {
            return;
        };
        let own: &NSView = view;
        match place {
            Place::Top => column.insertArrangedSubview_atIndex(part, 0),
            Place::AboveView => {
                let at = column
                    .arrangedSubviews()
                    .iter()
                    .position(|view| std::ptr::eq(&*view, own));
                column.insertArrangedSubview_atIndex(part, at.unwrap_or_default().try_into().unwrap_or_default());
            }
            Place::Bottom => column.addArrangedSubview(part),
        }
        pin_sides(part, &column, 0.0);
    }
}
