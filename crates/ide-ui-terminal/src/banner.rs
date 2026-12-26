//! A bar above the terminal with a short message, an optional button and a close button, hidden until needed.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{NSColor, NSControlSize, NSImageView, NSLineBreakMode, NSTextField, NSView};
use splat_i18n::t;

use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::ui_size;
use ide_ui_common::util::{label, ns, pin_edges, symbol};

pub(crate) struct Banner {
    root: Retained<NSView>,
    message: Retained<NSTextField>,
}

impl Banner {
    /// A banner with the symbol `symbol_name` in `tint` at full strength on a background of `tint`, whose button, if
    /// any, sends its action and whose close button sends `close` to `target`.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        symbol_name: &str,
        tint: &NSColor,
        target: &AnyObject,
        button: Option<(&str, Sel)>,
        close: Sel,
    ) -> Banner {
        let background = build::bare_box(mtm);
        background.setBorderWidth(0.0);
        background.setCornerRadius(0.0);
        background.setFillColor(tint);
        let row = build::row(mtm, ide_ui_common::style::space::M, &[]);
        row.setEdgeInsets(build::insets(5.0, 10.0, 5.0, 8.0));
        if let Some(image) = symbol(symbol_name, "") {
            let icon = NSImageView::imageViewWithImage(&image, mtm);
            ui_size::follow_symbol_image(&icon, symbol_name, "");
            icon.setContentTintColor(Some(&tint.colorWithAlphaComponent(1.0)));
            row.addArrangedSubview(&icon);
        }
        let message = label(mtm, "");
        message.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        message.setContentCompressionResistancePriority_forOrientation(
            1.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        row.addArrangedSubview(&message);
        row.addArrangedSubview(&build::spacer(mtm));
        if let Some((title, action)) = button {
            let button = build::button(mtm, title, target, action);
            button.setControlSize(NSControlSize::Small);
            row.addArrangedSubview(&button);
        }
        let dismiss = ui_size::symbol_button(mtm, "xmark", t("Schließen"), 10.0, Some(target), close);
        dismiss.setContentTintColor(Some(&paint::text_muted()));
        row.addArrangedSubview(&dismiss);
        let root = NSView::new(mtm);
        root.addSubview(&background);
        pin_edges(&background, &root);
        root.addSubview(&row);
        pin_edges(&row, &root);
        let line = build::line(mtm);
        root.addSubview(&line);
        ide_ui_common::util::pin_sides(&line, &root, 0.0);
        ide_ui_common::util::activate([line.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor())]);
        root.setHidden(true);
        ide_ui_common::scale::follow(&root);
        Banner { root, message }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.root
    }

    pub(crate) fn show(&self, text: &str) {
        self.message.setStringValue(&ns(text));
        self.root.setHidden(false);
    }

    pub(crate) fn hide(&self) {
        self.root.setHidden(true);
    }
}
