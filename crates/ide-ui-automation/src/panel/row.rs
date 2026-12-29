//! A row of the Automation panel: a heading, or a symbol with a title and a line under it, and a switch.

use ide_ui_common::util::{activate, label, ns, set_label};
use ide_ui_common::{build, paint, panel, style, ui_size};
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSImageView, NSLayoutConstraintOrientation, NSLayoutPriorityDefaultLow, NSLineBreakMode,
    NSStackViewGravity, NSView,
};
use splat_i18n::t;

use super::AutomationPanel;
use crate::lines::{Line, Look, Subject};

pub(super) const HEADING: f64 = 26.0;
pub(super) const HEIGHT: f64 = 40.0;

/// The symbol of `look`, what it says and its colour; the shapes differ, so the state reads without colour.
fn symbol(look: Look) -> (&'static str, &'static str, Retained<NSColor>) {
    match look {
        Look::Question => ("questionmark.bubble", t("Rückfrage"), paint::orange()),
        Look::Acceptance => ("checkmark.circle.badge.questionmark", t("Zur Abnahme"), paint::orange()),
        Look::Finding => ("lightbulb", t("Befund"), paint::accent()),
        Look::Failure => ("xmark.octagon", t("Fehlgeschlagen"), paint::red()),
        Look::SignIn => ("person.badge.key", t("Anmeldung nötig"), paint::orange()),
        Look::Unclear => ("questionmark.circle", t("Unklar"), paint::orange()),
        Look::Waits => ("hand.raised", crate::model::waits(), paint::orange()),
        Look::Issue => ("smallcircle.filled.circle", t("Issue"), paint::orange()),
        Look::Running => ("play.circle.fill", t("Läuft"), paint::green()),
        Look::On => ("clock", t("Eingeschaltet"), paint::text_muted()),
        Look::Off | Look::None => ("clock.badge.xmark", t("Aus"), paint::text_muted()),
        Look::Recurring => (
            "arrow.triangle.2.circlepath",
            t("Wiederkehrender Auftrag"),
            paint::text_muted(),
        ),
    }
}

pub(super) fn view(owner: &AutomationPanel, line: &Line, place: usize) -> Retained<NSView> {
    let mtm = owner.mtm();
    if line.is_heading() {
        return panel::section_cell(mtm, &line.title).into_super();
    }
    let (name, says, tint) = symbol(line.look);
    let icon = NSImageView::new(mtm);
    ui_size::follow_symbol_image(&icon, name, says);
    icon.setContentTintColor(Some(&tint));
    let title = label(mtm, &line.title);
    ui_size::set_system_font(&title, style::BODY);
    let detail = label(mtm, &line.detail);
    ui_size::set_system_font(&detail, style::SMALL);
    detail.setTextColor(Some(&paint::text_muted()));
    for text in [&title, &detail] {
        text.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        text.setContentCompressionResistancePriority_forOrientation(
            NSLayoutPriorityDefaultLow,
            NSLayoutConstraintOrientation::Horizontal,
        );
    }
    title.setToolTip(Some(&ns(&line.title)));
    detail.setToolTip(Some(&ns(&line.detail)));
    let texts = build::column(mtm, 1.0, &[&title, &detail]);
    let row = build::row(mtm, style::space::S, &[]);
    row.addView_inGravity(&icon, NSStackViewGravity::Leading);
    row.addView_inGravity(&texts, NSStackViewGravity::Leading);
    if let Some(on) = line.on {
        let switch = ide_ui_settings::form::switch(mtm, owner, sel!(ideAutomationSwitch:), on);
        switch.setTag(isize::try_from(place).unwrap_or(-1));
        set_label(&switch, Some(&line.title));
        row.addView_inGravity(&switch, NSStackViewGravity::Trailing);
    }
    let offer = match (&line.subject, line.look) {
        (Subject::Agree(_), _) => Some((t("Bestätigen …"), sel!(ideAutomationAgree:))),
        (Subject::Need { .. }, Look::SignIn) => Some((t("Anmelden …"), sel!(ideAutomationServices:))),
        _ => None,
    };
    if let Some((words, action)) = offer {
        let button = build::small_button(mtm, words, owner, action);
        button.setTag(isize::try_from(place).unwrap_or(-1));
        set_label(&button, Some(&format!("{words}: {}", line.title)));
        row.addView_inGravity(&button, NSStackViewGravity::Trailing);
    }
    row.setEdgeInsets(build::insets(0.0, 0.0, 0.0, style::space::S));
    activate([icon.widthAnchor().constraintEqualToConstant(ui_size::scaled(18.0))]);
    if line.subject == Subject::Recurring {
        row.setToolTip(Some(&ns(t(
            "Steht in der Workflow-Datei des Projekts und wird dort geändert.",
        ))));
    }
    row.setAccessibilityLabel(Some(&ns(&format!("{}, {says}, {}", line.title, line.detail))));
    row.into_super()
}
