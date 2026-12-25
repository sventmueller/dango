//! A line of the list: the extension's name over what it brings, and its button.

use ide_ui_common::paint;
use ide_ui_common::style;
use ide_ui_common::util::{activate, label, ns, set_action, set_label};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSBox, NSBoxType, NSButton, NSControlSize, NSLayoutConstraintOrientation,
    NSLineBreakMode, NSProgressIndicator, NSProgressIndicatorStyle, NSStackView, NSSwitch, NSTableCellView,
    NSTextField, NSView,
};
use objc2_foundation::{NSNumber, NSNumberFormatter, NSNumberFormatterStyle};
use splat_i18n::t;

use super::ExtensionsPage;
use crate::listing::{Action, Line};

/// The room of a line at the default interface size.
pub(super) const HEIGHT: f64 = 46.0;
const INSET: f64 = 6.0;
const PROGRESS: f64 = 80.0;

/// What stands at the end of a line beside its switch.
enum Offer {
    /// A button of these words.
    Press(&'static str),
    /// How far it got in percent, where that is known, and the button that cancels.
    Progress(Option<u8>),
    /// Words that say why there is nothing to press.
    Says(&'static str),
    Nothing,
}

fn offer(line: &Line) -> Offer {
    match &line.action {
        Action::Install(_) => Offer::Press(t("Installieren")),
        Action::Working(percent) => Offer::Progress(*percent),
        Action::Use(_) => Offer::Press(t("Verwenden")),
        // The line's switch says it already.
        Action::Off | Action::Ready if line.enabled.is_some() => Offer::Nothing,
        Action::Adopt(_) | Action::Off => Offer::Press(t("Einschalten")),
        Action::Ready => Offer::Says(t("Installiert")),
        Action::Update(_) => Offer::Press(t("Aktualisieren")),
        Action::TooNew => Offer::Says(t("Braucht neuere App")),
        Action::TooOld => Offer::Says(t("Veraltet")),
        Action::Broken => Offer::Says(t("Beschädigt")),
    }
}

pub(super) fn cell(page: &ExtensionsPage, line: &Line, row: usize, is_last: bool) -> Retained<NSView> {
    let mtm = page.mtm();
    let cell = NSTableCellView::new(mtm);
    let title = label(mtm, &line.title);
    title.setFont(Some(&style::medium(style::BODY)));
    let detail = label(mtm, &line.detail);
    detail.setFont(Some(&style::small_system()));
    let colour = if line.failed { paint::red() } else { paint::text_muted() };
    detail.setTextColor(Some(&colour));
    detail.setToolTip(Some(&ns(&line.detail)));
    let end = end(page, line, row);
    for view in [&***title, &***detail, &**end] {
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
                .constraintLessThanOrEqualToAnchor_constant(&end.leadingAnchor(), -INSET),
        ]);
    }
    activate([
        title.bottomAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        detail
            .topAnchor()
            .constraintEqualToAnchor_constant(&cell.centerYAnchor(), 1.0),
        end.trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -INSET),
        end.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    if !is_last {
        separate(&cell);
    }
    ide_ui_common::scale::follow(&cell);
    cell.into_super()
}

/// Draws the line between this row and the next.
fn separate(cell: &NSView) {
    let rule = NSBox::new(cell.mtm());
    rule.setBoxType(NSBoxType::Separator);
    cell.addSubview(&rule);
    rule.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        rule.leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), INSET),
        rule.trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -INSET),
        rule.bottomAnchor().constraintEqualToAnchor(&cell.bottomAnchor()),
    ]);
}

/// What can be done with the extension of `line`, and its switch.
fn end(page: &ExtensionsPage, line: &Line, row: usize) -> Retained<NSStackView> {
    let mtm = page.mtm();
    let tag = isize::try_from(row).unwrap_or(-1);
    let end = super::build::row(mtm, &[]);
    let press = |words: &str| {
        // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(words), None, None, mtm) };
        button.setBezelStyle(NSBezelStyle::Push);
        button.setControlSize(NSControlSize::Small);
        button.setTag(tag);
        set_action(&button, page, sel!(ideExtensionsAct:));
        set_label(&button, Some(&format!("{words}: {}", line.title)));
        end.addArrangedSubview(&button);
    };
    match offer(line) {
        Offer::Press(words) => press(words),
        Offer::Progress(percent) => {
            end.addArrangedSubview(&progress(mtm, percent, &line.title));
            press(t("Abbrechen"));
        }
        Offer::Says(words) => {
            let says = label(mtm, words);
            says.setFont(Some(&style::small_system()));
            says.setTextColor(Some(&paint::text_muted()));
            end.addArrangedSubview(&says);
        }
        Offer::Nothing => {}
    }
    if let Some(on) = line.enabled {
        let switch = NSSwitch::new(mtm);
        switch.setControlSize(NSControlSize::Small);
        switch.setState(isize::from(on));
        switch.setTag(tag);
        switch.setEnabled(!matches!(line.action, Action::Working(_)));
        set_action(&switch, page, sel!(ideExtensionsEnable:));
        set_label(&switch, Some(&format!("{}: {}", t("Eingeschaltet"), line.title)));
        end.addArrangedSubview(&switch);
    }
    end
}

fn progress(mtm: MainThreadMarker, percent: Option<u8>, title: &str) -> Retained<NSProgressIndicator> {
    let bar = NSProgressIndicator::new(mtm);
    bar.setStyle(NSProgressIndicatorStyle::Bar);
    bar.setControlSize(NSControlSize::Small);
    bar.setIndeterminate(percent.is_none());
    match percent {
        Some(percent) => bar.setDoubleValue(f64::from(percent)),
        // SAFETY: The method takes any sender, and none.
        None => unsafe { bar.startAnimation(None) },
    }
    bar.setAccessibilityLabel(Some(&ns(title)));
    bar.widthAnchor().constraintEqualToConstant(PROGRESS).setActive(true);
    bar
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
