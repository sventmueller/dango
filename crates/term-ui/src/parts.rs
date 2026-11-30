//! What a session's pane holds around its view, each built the first time it is needed rather than with every
//! session: the find bar and the notice above the view, the input field below it.

use std::cell::OnceCell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSColor, NSLayoutConstraintOrientation, NSStackView, NSStackViewDistribution, NSUserInterfaceLayoutOrientation,
    NSView,
};

use crate::banner::Banner;
use crate::find::FindBar;
use crate::kit::pin_sides;
use crate::view::TerminalView;

/// Where a part goes in the pane's column.
pub(crate) enum Place {
    /// Above everything, as the find bar.
    Top,
    /// Right above the view, as the notice.
    AboveView,
    /// Below the view, as the input field.
    Bottom,
}

/// The column of a session's pane and the parts built into it so far.
#[derive(Default)]
pub(crate) struct Parts {
    /// Held weakly, as the column holds the view.
    column: OnceCell<Weak<NSStackView>>,
    notice: OnceCell<Banner>,
    find: OnceCell<FindBar>,
}

impl TerminalView {
    /// The column of the pane, which shows the view alone until a part above or below it is needed; the view takes
    /// the height they leave.
    pub(crate) fn assemble(&self, mtm: MainThreadMarker) -> Retained<NSView> {
        let column = NSStackView::new(mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setDistribution(NSStackViewDistribution::Fill);
        column.setSpacing(crate::kit::space::NONE);
        column.addArrangedSubview(self);
        pin_sides(self, &column, 0.0);
        let _ = self.ivars().parts.column.set(Weak::from(&*column));
        self.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
        self.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
        self.update_field();
        column.into_super()
    }

    /// Puts `part` into the pane's column at `place`.
    pub(crate) fn add_part(&self, part: &NSView, place: Place) {
        let Some(column) = self.ivars().parts.column.get().and_then(Weak::load) else {
            return;
        };
        let own: &NSView = self;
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

    /// The notice above the view, built the first time one shows.
    pub(crate) fn notice(&self) -> &Banner {
        let parts = &self.ivars().parts;
        if let Some(notice) = parts.notice.get() {
            return notice;
        }
        let target: &AnyObject = self;
        let notice = Banner::new(
            self.mtm(),
            "exclamationmark.triangle",
            &NSColor::systemOrangeColor().colorWithAlphaComponent(0.16),
            target,
            None,
            sel!(termDismissNotice:),
        );
        self.add_part(notice.view(), Place::AboveView);
        parts.notice.get_or_init(|| notice)
    }

    /// The notice, if one ever showed.
    pub(crate) fn notice_built(&self) -> Option<&Banner> {
        self.ivars().parts.notice.get()
    }

    /// The find bar at the top, built the first time it opens.
    pub(crate) fn find_bar(&self) -> &FindBar {
        let parts = &self.ivars().parts;
        if let Some(find) = parts.find.get() {
            return find;
        }
        let find = FindBar::new(self.mtm(), self.id());
        self.add_part(find.view(), Place::Top);
        parts.find.get_or_init(|| find)
    }

    /// The find bar, if it ever opened.
    pub(crate) fn find_built(&self) -> Option<&FindBar> {
        self.ivars().parts.find.get()
    }
}
