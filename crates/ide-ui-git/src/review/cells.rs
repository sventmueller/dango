//! The rows of the review that span its table: a file's header, a hunk's, a finding, a notice and the button that
//! shows the rest of a long hunk.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSBoxType, NSButton, NSButtonType, NSControlSize, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSImageView, NSStackView, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
    NSWorkspace,
};
use objc2_foundation::{NSEdgeInsets, NSSize};
use splat_i18n::{t, tf};

use super::ReviewDiff;
use super::model::{ReviewFile, counts, shown_path};
use crate::cells::{change_mark, letter_label};
use ide_ui_common::paint;
use ide_ui_common::scale;
use ide_ui_common::style::space;
use ide_ui_common::ui_size::{DEFAULT, font_like, scaled};
use ide_ui_common::util::{label, ns, set_action, set_label, symbol_at};

/// Where a finding begins, under its hunk's checkbox.
pub(crate) const NOTE_LEADING: f64 = 36.0;
/// The room of a finding's symbol, before its text.
pub(crate) const NOTE_SYMBOL: f64 = 20.0;
/// The room a finding's text leaves for a scroller and the far edge.
pub(crate) const NOTE_CHROME: f64 = 28.0;
/// The space above and below a finding's text.
pub(crate) const NOTE_PAD: f64 = 4.0;

fn row(mtm: MainThreadMarker, leading: f64) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(space::S);
    row.setEdgeInsets(NSEdgeInsets {
        top: 0.0,
        left: leading,
        bottom: 0.0,
        right: 8.0,
    });
    row
}

fn checkbox(review: &ReviewDiff, title: &str, action: Sel, tag: usize, on: bool, enabled: bool) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::checkboxWithTitle_target_action(&ns(title), None, None, review.mtm()) };
    set_action(&button, review, action);
    button.setTag(isize::try_from(tag).unwrap_or(-1));
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    button.setEnabled(enabled);
    button
}

/// A file's header: its disclosure, change, path, counts and the checkbox that marks it as looked through.
pub(crate) fn file_header(
    review: &ReviewDiff,
    file: &ReviewFile,
    f: usize,
    open: bool,
    enabled: bool,
) -> Retained<NSView> {
    let mtm = review.mtm();
    let row = row(mtm, 6.0);
    let path = file.path().display().to_string();
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let disclosure = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), None, None, mtm) };
    set_action(&disclosure, review, sel!(ideReviewDisclose:));
    disclosure.setBezelStyle(objc2_app_kit::NSBezelStyle::Disclosure);
    disclosure.setButtonType(NSButtonType::PushOnPushOff);
    disclosure.setTitle(&ns(""));
    disclosure.setTag(isize::try_from(f).unwrap_or(-1));
    disclosure.setState(if open {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    set_label(&disclosure, Some(&path));
    let mark = change_mark(file.diff.change);
    let letter = letter_label(mtm, mark);
    letter.setToolTip(Some(&ns(mark.word())));
    set_label(&letter, Some(mark.word()));
    let name = label(mtm, &shown_path(file));
    name.setFont(Some(&NSFont::boldSystemFontOfSize(NSFont::systemFontSize())));
    let (added, removed) = counts(&file.diff);
    let plus = label(mtm, &format!("+{added}"));
    plus.setTextColor(Some(&paint::green()));
    let minus = label(mtm, &format!("−{removed}"));
    minus.setTextColor(Some(&paint::red()));
    let spoken = tf(
        "{} Zeilen hinzugefügt, {} entfernt",
        &[&added.to_string(), &removed.to_string()],
    );
    set_label(&plus, Some(&spoken));
    ide_ui_common::util::hide_from_voiceover(&minus);
    for field in [&plus, &minus] {
        field.setFont(Some(&ide_ui_common::style::mono(ide_ui_common::style::SMALL)));
    }
    let viewed = checkbox(
        review,
        t("Durchgesehen"),
        sel!(ideReviewViewed:),
        f,
        file.viewed,
        enabled,
    );
    set_label(&viewed, Some(&tf("{} durchgesehen", &[&path])));
    for view in [&*disclosure as &NSView, &letter, &name, &plus, &minus, &viewed] {
        row.addArrangedSubview(view);
    }
    scale::set_room_after(&row, space::XL, &minus);
    scale::follow(&row);
    row.into_super()
}

/// A hunk's header: the checkbox that keeps it, when the caller named the hunk, then its `@@` line.
pub(crate) fn hunk_header(
    review: &ReviewDiff,
    file: &ReviewFile,
    h: usize,
    tag: usize,
    (enabled, excerpt): (bool, bool),
) -> Retained<NSView> {
    let mtm = review.mtm();
    let row = row(mtm, 12.0);
    if let Some(entry) = file.hunks.get(h) {
        let accept = checkbox(
            review,
            t("Annehmen"),
            sel!(ideReviewHunk:),
            tag,
            entry.accepted,
            enabled && !entry.locked,
        );
        accept.setControlSize(NSControlSize::Small);
        accept.setFont(Some(&ide_ui_common::style::small_system()));
        let spoken = tf(
            "Abschnitt {} von {} in {} annehmen",
            &[
                &(h + 1).to_string(),
                &file.diff.hunks.len().to_string(),
                &file.path().display().to_string(),
            ],
        );
        set_label(&accept, Some(&spoken));
        row.addArrangedSubview(&accept);
    }
    if let Some(title) = crate::diff_view::hunk_title_label(mtm, &file.diff, h) {
        row.addArrangedSubview(&title);
    }
    if excerpt {
        row.addArrangedSubview(&small_button(
            review,
            t("Ausschnitt schließen"),
            sel!(ideReviewCloseExcerpt:),
            tag,
        ));
    }
    scale::follow(&row);
    row.into_super()
}

fn small_button(review: &ReviewDiff, title: &str, action: Sel, tag: usize) -> Retained<NSButton> {
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, review.mtm()) };
    set_action(&button, review, action);
    button.setControlSize(NSControlSize::Small);
    button.setFont(Some(&ide_ui_common::style::small_system()));
    button.setTag(isize::try_from(tag).unwrap_or(-1));
    button
}

/// Why a file shows no lines, with the checkbox that keeps it as a whole when the caller named it so.
pub(crate) fn whole_file_notice(
    review: &ReviewDiff,
    file: &ReviewFile,
    text: &str,
    tag: usize,
    enabled: bool,
) -> Retained<NSView> {
    let mtm = review.mtm();
    let row = row(mtm, 12.0);
    if let Some(entry) = file.hunks.first() {
        let accept = checkbox(
            review,
            t("Annehmen"),
            sel!(ideReviewHunk:),
            tag,
            entry.accepted,
            enabled && !entry.locked,
        );
        accept.setControlSize(NSControlSize::Small);
        accept.setFont(Some(&ide_ui_common::style::small_system()));
        set_label(&accept, Some(&tf("{} annehmen", &[&file.path().display().to_string()])));
        row.addArrangedSubview(&accept);
    }
    let field = label(mtm, text);
    field.setTextColor(Some(&paint::text_muted()));
    row.addArrangedSubview(&field);
    scale::follow(&row);
    row.into_super()
}

/// The font of a finding at the interface size.
pub(crate) fn note_font() -> Retained<NSFont> {
    font_like(&ide_ui_common::style::small_system())
}

/// A wrapping label in the style of a finding.
pub(crate) fn note_label(mtm: MainThreadMarker, text: &str) -> Retained<objc2_app_kit::NSTextField> {
    let field = objc2_app_kit::NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setFont(Some(&note_font()));
    field.setTextColor(Some(&paint::text()));
    field.setSelectable(true);
    field
}

/// One of the checker's findings about a hunk, its text wrapped at `width`, on a tint of its own.
pub(crate) fn note(mtm: MainThreadMarker, text: &str, width: f64) -> Retained<NSView> {
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let tint = paint::orange().colorWithAlphaComponent(if strong { 0.28 } else { 0.12 });
    let plate = NSBox::new(mtm);
    plate.setBoxType(NSBoxType::Custom);
    plate.setTitlePosition(NSTitlePosition::NoTitle);
    plate.setBorderWidth(0.0);
    plate.setFillColor(&tint);
    plate.setContentViewMargins(NSSize::new(0.0, 0.0));
    let Some(content) = plate.contentView() else {
        return plate.into_super();
    };
    let field = note_label(mtm, text);
    field.setPreferredMaxLayoutWidth(width);
    set_label(&field, Some(t("Befund des Prüfers")));
    let icon = symbol_at("exclamationmark.bubble", "", scaled(DEFAULT))
        .map(|image| NSImageView::imageViewWithImage(&image, mtm));
    let mut constraints = vec![
        field
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&content.leadingAnchor(), scaled(NOTE_LEADING + NOTE_SYMBOL)),
        field.widthAnchor().constraintEqualToConstant(width),
        field
            .topAnchor()
            .constraintEqualToAnchor_constant(&content.topAnchor(), scaled(NOTE_PAD)),
    ];
    content.addSubview(&field);
    field.setTranslatesAutoresizingMaskIntoConstraints(false);
    if let Some(icon) = icon {
        icon.setContentTintColor(Some(&paint::orange()));
        icon.setAccessibilityElement(false);
        icon.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(&icon);
        constraints.push(
            icon.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), scaled(NOTE_LEADING)),
        );
        constraints.push(
            icon.firstBaselineAnchor()
                .constraintEqualToAnchor(&field.firstBaselineAnchor()),
        );
    }
    ide_ui_common::util::activate(constraints);
    plate.into_super()
}

/// Why a file shows no lines, as the diff tab says it.
pub(crate) fn notice(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let row = row(mtm, NOTE_LEADING);
    let field = label(mtm, text);
    field.setTextColor(Some(&paint::text_muted()));
    row.addArrangedSubview(&field);
    scale::follow(&row);
    row.into_super()
}

/// The button that shows the `hidden` lines of a long hunk past those on view.
pub(crate) fn more(review: &ReviewDiff, tag: usize, hidden: usize) -> Retained<NSView> {
    let row = row(review.mtm(), NOTE_LEADING);
    let title = tf("Weitere {} Zeilen zeigen", &[&hidden.to_string()]);
    row.addArrangedSubview(&small_button(review, &title, sel!(ideReviewMore:), tag));
    scale::follow(&row);
    row.into_super()
}
