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

/// The column of a session's pane and the parts built into it so far.
#[derive(Default)]
pub(crate) struct Parts {
    /// Held weakly, as the column holds the view.
    column: OnceCell<Weak<NSStackView>>,
    notice: OnceCell<Banner>,
    find: OnceCell<FindBar>,
}

impl Parts {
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

    /// The notice above the view, built the first time one shows.
    pub(crate) fn notice(&self, view: &TerminalView) -> &Banner {
        if let Some(notice) = self.notice.get() {
            return notice;
        }
        let target: &AnyObject = view;
        let notice = Banner::new(
            view.mtm(),
            "exclamationmark.triangle",
            &NSColor::systemOrangeColor().colorWithAlphaComponent(0.16),
            target,
            None,
            sel!(termDismissNotice:),
        );
        self.add(view, notice.view(), Place::AboveView);
        self.notice.get_or_init(|| notice)
    }

    /// The notice, if one ever showed.
    pub(crate) fn notice_built(&self) -> Option<&Banner> {
        self.notice.get()
    }

    /// The find bar at the top, built the first time it opens.
    pub(crate) fn find_bar(&self, view: &TerminalView) -> &FindBar {
        if let Some(find) = self.find.get() {
            return find;
        }
        let find = FindBar::new(view.mtm(), view.id());
        self.add(view, find.view(), Place::Top);
        self.find.get_or_init(|| find)
    }

    /// The find bar, if it ever opened.
    pub(crate) fn find_built(&self) -> Option<&FindBar> {
        self.find.get()
    }

    /// Searches for what the find bar holds: `None` anew as its text or options changed, `Some(true)` the next match,
    /// `Some(false)` the previous one.
    pub(crate) fn find_step(&self, view: &TerminalView, step: Option<bool>) {
        let Some(find) = self.find_built().filter(|find| find.is_open()) else {
            return;
        };
        let (pattern, options) = (find.pattern(), find.options());
        let forward = step.unwrap_or(false);
        let result = view
            .with_session(|session| session.find(&pattern, options, forward))
            .unwrap_or_else(|| Err(ide_core::explain::Explained(String::new())));
        find.show(&result);
        view.ivars().screen.refresh(view, true);
    }
}
