//! What the Git panel shows for a commit message a model writes (E88, E101): the button in the message's corner and,
//! below the message, the note that it needs checking with what can be done about it.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSStackView,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use splat_i18n::t;

use crate::panel::GitPanel;
use ide_ui_common::ui_size;
use ide_ui_common::util::{borderless_button, ns};

/// How far the button that asks a model for the message keeps from the message box's corner.
const AI_INSET: f64 = 4.0;

/// What follows a message a model wrote (E101): the note that it needs checking, writing it again, taking it back, and
/// the request that went out.
pub(crate) struct AiBox {
    pub(crate) view: Retained<NSStackView>,
    /// The note and the buttons that stay until the user's first own change.
    pub(crate) written: Retained<NSStackView>,
    pub(crate) sent: Retained<NSButton>,
}

impl AiBox {
    pub(crate) fn new(mtm: MainThreadMarker, panel: &GitPanel) -> AiBox {
        let icon = NSImageView::new(mtm);
        ui_size::follow_symbol_image(&icon, "sparkles", "");
        icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        ide_ui_common::util::hide_from_voiceover(&icon);
        let note = NSTextField::wrappingLabelWithString(&ns(t("Von AI erstellt, bitte prüfen")), mtm);
        ui_size::set_font(&note, &ide_ui_common::style::small_system());
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        note.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
        let line = NSStackView::new(mtm);
        line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        ui_size::follow_spacing(&line, ide_ui_common::style::space::XS);
        line.addArrangedSubview(&icon);
        line.addArrangedSubview(&note);
        let link = |title: &str, action: Sel| {
            let button = borderless_button(mtm, title, Some(panel), action);
            ui_size::set_font(&button, &ide_ui_common::style::small_system());
            button.setContentTintColor(Some(&NSColor::controlAccentColor()));
            button.setContentCompressionResistancePriority_forOrientation(
                100.0,
                NSLayoutConstraintOrientation::Horizontal,
            );
            button
        };
        let again = link(t("Neu erzeugen"), sel!(ideGitMessage:));
        let undo = link(t("Widerrufen"), sel!(ideGitUndoMessage:));
        let sent = link(t("Gesendeten Inhalt zeigen"), sel!(ideGitShowSent:));
        let buttons = NSStackView::new(mtm);
        buttons.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        ui_size::follow_spacing(&buttons, ide_ui_common::style::space::L);
        buttons.addArrangedSubview(&again);
        buttons.addArrangedSubview(&undo);
        let written = NSStackView::new(mtm);
        written.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        written.setAlignment(NSLayoutAttribute::Leading);
        ui_size::follow_spacing(&written, ide_ui_common::style::space::XXS);
        written.addArrangedSubview(&line);
        written.addArrangedSubview(&buttons);
        let view = NSStackView::new(mtm);
        view.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        view.setAlignment(NSLayoutAttribute::Leading);
        ui_size::follow_spacing(&view, ide_ui_common::style::space::XXS);
        view.addArrangedSubview(&written);
        view.addArrangedSubview(&sent);
        view.setAccessibilityLabel(Some(&ns(t("Commit-Nachricht von AI"))));
        AiBox { view, written, sent }
    }
}

/// The button that asks a model for the message, in the corner of the message box `container`.
pub(crate) fn button(mtm: MainThreadMarker, panel: &GitPanel, container: &NSView) -> Retained<NSButton> {
    let ai = ui_size::symbol_button(
        mtm,
        "sparkles",
        t("Commit-Nachricht erzeugen"),
        ide_ui_common::style::symbol::SMALL,
        Some(panel),
        sel!(ideGitMessage:),
    );
    ai.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    container.addSubview(&ai);
    ai.setTranslatesAutoresizingMaskIntoConstraints(false);
    let corner = [
        (
            ai.trailingAnchor()
                .constraintEqualToAnchor_constant(&container.trailingAnchor(), -AI_INSET),
            -AI_INSET,
        ),
        (
            ai.topAnchor()
                .constraintEqualToAnchor_constant(&container.topAnchor(), AI_INSET),
            AI_INSET,
        ),
    ];
    for (constraint, base) in corner {
        ui_size::follow_length(&constraint, base);
        constraint.setActive(true);
    }
    ai
}
