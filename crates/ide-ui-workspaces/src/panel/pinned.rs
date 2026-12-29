//! The row the host pins above the workspaces: a symbol, a label and a number, on the ground of a selected row while
//! what it stands for shows.

use std::cell::RefCell;

use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::style::{self, space};
use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, label, ns, pin_edges, set_action, set_label};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSButton, NSColor, NSImageView, NSLayoutConstraintOrientation, NSLineBreakMode,
    NSTextField, NSView,
};

use crate::model::PinnedRow;

/// The rounding of the selection of the list below.
const RADIUS: f64 = 6.0;
/// How far the symbol and the number keep from the row's edges.
const PADDING: f64 = 9.0;

pub(super) struct Pinned {
    ground: Retained<NSBox>,
    symbol: Retained<NSImageView>,
    label: Retained<NSTextField>,
    count: Retained<NSTextField>,
    button: Retained<NSButton>,
    shows: RefCell<Option<PinnedRow>>,
}

impl Pinned {
    /// The row, empty, which sends `action` to `target` when the user picks it.
    pub(super) fn new(mtm: MainThreadMarker, target: &AnyObject, action: Sel) -> Pinned {
        let symbol = NSImageView::new(mtm);
        symbol.setContentTintColor(Some(&paint::accent()));
        let name = label(mtm, "");
        ui_size::set_system_font(&name, style::BODY);
        name.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        name.setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
        let count = label(mtm, "");
        ui_size::set_system_font(&count, style::BODY);
        count.setTextColor(Some(&paint::text_muted()));
        let line = build::row(
            mtm,
            build::Follow(space::M),
            &[&symbol, &name, &build::spacer(mtm), &count],
        );
        line.setEdgeInsets(build::insets(0.0, PADDING, 0.0, PADDING));
        line.setAccessibilityElement(false);
        // Lies over the row, so the whole of it takes the click, the keyboard's focus and VoiceOver.
        let button = NSButton::new(mtm);
        button.setTitle(&ns(""));
        button.setBordered(false);
        button.setTransparent(true);
        set_action(&button, target, action);
        let ground = build::bare_box(mtm);
        ground.setCornerRadius(RADIUS);
        ground.setBorderWidth(0.0);
        ground.setFillColor(&NSColor::clearColor());
        ground.addSubview(&line);
        ground.addSubview(&button);
        pin_edges(&line, &ground);
        pin_edges(&button, &ground);
        for text in [&name, &count] {
            text.setAccessibilityElement(false);
        }
        activate([symbol.centerYAnchor().constraintEqualToAnchor(&ground.centerYAnchor())]);
        Pinned {
            ground,
            symbol,
            label: name,
            count,
            button,
            shows: RefCell::default(),
        }
    }

    pub(super) fn view(&self) -> Option<&NSView> {
        self.shows.borrow().is_some().then_some(&**self.ground)
    }

    pub(super) fn show(&self, row: Option<PinnedRow>) {
        if *self.shows.borrow() == row {
            return;
        }
        if let Some(row) = &row {
            ui_size::follow_symbol_image(&self.symbol, &row.symbol, "");
            self.label.setStringValue(&ns(&row.label));
            self.count.setStringValue(&ns(&number(row.count)));
            self.count.setHidden(row.count == 0);
            set_label(&self.button, Some(&spoken(row)));
            self.button.setAccessibilitySelected(row.shown);
            let ground = if row.shown {
                paint::selected_inactive()
            } else {
                NSColor::clearColor()
            };
            self.ground.setFillColor(&ground);
        }
        self.shows.replace(row);
    }

    #[cfg(feature = "selftest")]
    pub(super) fn row(&self) -> Option<PinnedRow> {
        self.shows.borrow().clone()
    }

    #[cfg(feature = "selftest")]
    pub(super) fn press(&self) {
        // SAFETY: the button's action takes any sender, and none is given.
        unsafe { self.button.performClick(None) };
    }
}

/// The number at the row's end, which stays narrow however many there are.
fn number(count: usize) -> String {
    match count {
        0 => String::new(),
        1..=99 => count.to_string(),
        _ => "99+".to_owned(),
    }
}

fn spoken(row: &PinnedRow) -> String {
    match row.spoken.as_str() {
        "" => row.label.clone(),
        spoken => format!("{}, {spoken}", row.label),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_says_its_number_in_words_and_shows_none_for_nothing() {
        let row = |count, spoken: &str| PinnedRow {
            label: "Hub".into(),
            count,
            symbol: "tray".into(),
            spoken: spoken.into(),
            shown: false,
        };
        assert_eq!(spoken(&row(3, "3 wait")), "Hub, 3 wait");
        assert_eq!(spoken(&row(0, "")), "Hub");
        assert_eq!([number(0), number(99), number(100)], ["", "99", "99+"]);
    }
}
