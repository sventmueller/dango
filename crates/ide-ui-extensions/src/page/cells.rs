//! A line of the list: the extension's name over what it brings, and its button.

use ide_ui_common::paint;
use ide_ui_common::style;
use ide_ui_common::util::{activate, label, ns, set_action, set_label};
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSControlSize, NSLayoutConstraintOrientation, NSLineBreakMode, NSTableCellView,
    NSTextField, NSView,
};
use objc2_foundation::{NSNumber, NSNumberFormatter, NSNumberFormatterStyle};
use splat_i18n::{t, tf};

use super::ExtensionsPage;
use crate::listing::{Action, Line};

/// The room of a line at the default interface size.
pub(super) const HEIGHT: f64 = 46.0;
const INSET: f64 = 6.0;

/// What the button says, and whether it can be pressed.
fn button_words(action: &Action) -> (String, bool) {
    let plain = |words: &str| words.to_owned();
    match action {
        Action::Install(_) => (plain(t("Installieren")), true),
        Action::Working(Some(percent)) => (tf("{} % – Abbrechen", &[&percent.to_string()]), true),
        Action::Working(None) => (plain(t("Abbrechen")), true),
        Action::Use(_) => (plain(t("Verwenden")), true),
        Action::Adopt(_) | Action::Off => (plain(t("Einschalten")), true),
        Action::Ready => (plain(t("Installiert")), false),
        Action::Update(_) => (plain(t("Aktualisieren")), true),
        Action::TooNew => (plain(t("Braucht neuere App")), false),
        Action::TooOld => (plain(t("Veraltet")), false),
        Action::Broken => (plain(t("Beschädigt")), false),
    }
}

pub(super) fn cell(page: &ExtensionsPage, line: &Line, row: usize) -> Retained<NSView> {
    let mtm = page.mtm();
    let cell = NSTableCellView::new(mtm);
    let title = label(mtm, &line.title);
    title.setFont(Some(&style::medium(style::BODY)));
    let detail = label(mtm, &line.detail);
    detail.setFont(Some(&style::small_system()));
    let colour = if line.failed { paint::red() } else { paint::text_muted() };
    detail.setTextColor(Some(&colour));
    detail.setToolTip(Some(&ns(&line.detail)));
    let (words, enabled) = button_words(&line.action);
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(&words), None, None, mtm) };
    button.setBezelStyle(NSBezelStyle::Push);
    button.setControlSize(NSControlSize::Small);
    button.setTag(isize::try_from(row).unwrap_or(-1));
    button.setEnabled(enabled);
    set_action(&button, page, sel!(ideExtensionsAct:));
    set_label(&button, Some(&format!("{words}: {}", line.title)));
    for view in [&***title, &***detail, &***button] {
        cell.addSubview(view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&title)) };
    for field in [&title, &detail] {
        give_way(field);
        activate([
            field
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), INSET),
            field
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&button.leadingAnchor(), -INSET),
        ]);
    }
    activate([
        title.bottomAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        detail
            .topAnchor()
            .constraintEqualToAnchor_constant(&cell.centerYAnchor(), 1.0),
        button
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -INSET),
        button.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    ide_ui_common::scale::follow(&cell);
    cell.into_super()
}

/// Has `field` be cut at its end where the line is too narrow, and never the button.
pub(super) fn give_way(field: &NSTextField) {
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
}

/// `count` with the separators of the user's region.
pub(super) fn number(count: u64) -> String {
    let number = NSNumber::new_u64(count);
    NSNumberFormatter::localizedStringFromNumber_numberStyle(&number, NSNumberFormatterStyle::DecimalStyle).to_string()
}
