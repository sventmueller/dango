//! The cells of the two lists.

use ide_core::explain::Explain;
use ide_mac_sources::log::Entry;
use ide_mac_sources::wire::By;
use ide_ui_common::build::checkbox;
use ide_ui_common::paint;
use ide_ui_common::util::{center_y, label, ns, set_action};
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSLineBreakMode, NSTableCellView, NSView};
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle};
use splat_i18n::{t, tf};

use super::Chooser;

/// The cell of a chat: its name behind a tick, its number, and when it was last used.
pub(super) fn chat(chooser: &Chooser, column: &str, row: usize) -> Option<Retained<NSView>> {
    let mtm = chooser.mtm();
    chooser.chat(row, |chat, released, changes| match column {
        "chat" => {
            let unverified = chat.unverified_name.as_ref().map(|name| format!("~{name}"));
            let tick = checkbox(mtm, unverified.as_deref().unwrap_or(&chat.name));
            tick.setState(if released {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            tick.setEnabled(changes);
            tick.setTag(row.cast_signed());
            tick.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            set_action(&tick, chooser, sel!(ideSourcesChat:));
            tick.into_super().into_super()
        }
        "address" if chat.group => text(chooser, t("Gruppe")),
        "address" => text(chooser, chat.address.as_deref().unwrap_or_default()),
        _ if chat.last == 0 => text(chooser, ""),
        _ => text(chooser, &day(chat.last)),
    })
}

/// The cell of a query in the log.
pub(super) fn query(chooser: &Chooser, column: &str, row: usize) -> Option<Retained<NSView>> {
    chooser.query(row, |entry| match column {
        "at" => text(chooser, &day(entry.at)),
        "by" => text(chooser, by(&entry.by)),
        "what" => text(chooser, &what(entry)),
        _ => text(chooser, &outcome(entry)),
    })
}

fn by(by: &By) -> &str {
    match by {
        By::Central => t("Zentrale"),
        By::Automation { name } => name,
    }
}

fn what(entry: &Entry) -> String {
    let kind = match entry.what.as_str() {
        "chats" => t("Chats auflisten"),
        "messages" => t("Nachrichten lesen"),
        "search_messages" => t("Nachrichten suchen"),
        "events" => t("Termine lesen"),
        "reminders" => t("Erinnerungen lesen"),
        "name" => t("Name zu einer Nummer"),
        "before" => t("Änderung vorbereiten"),
        "change" => t("Eintrag ändern"),
        other => other,
    };
    if entry.detail.is_empty() {
        kind.to_owned()
    } else {
        tf("{}: {}", &[kind, &entry.detail])
    }
}

fn outcome(entry: &Entry) -> String {
    match &entry.refused {
        Some(refused) => refused.explain(),
        None => entry.count.to_string(),
    }
}

fn text(chooser: &Chooser, text: &str) -> Retained<NSView> {
    let label = label(chooser.mtm(), text);
    label.setTextColor(Some(&paint::text_muted()));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setToolTip(Some(&ns(text)));
    let cell = NSTableCellView::new(chooser.mtm());
    cell.addSubview(&label);
    // SAFETY: The label is a subview of the cell, which keeps it as long as it names it.
    unsafe { cell.setTextField(Some(&label)) };
    for constraint in [
        center_y(&label, &cell),
        label
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
        label
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&cell.trailingAnchor()),
    ] {
        constraint.setActive(true);
    }
    cell.into_super()
}

fn day(seconds: i64) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds since 1970 stay far below f64's exact range"
    )]
    let date = NSDate::dateWithTimeIntervalSince1970(seconds as f64);
    let (day, time) = (NSDateFormatterStyle::MediumStyle, NSDateFormatterStyle::ShortStyle);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(&date, day, time).to_string()
}
